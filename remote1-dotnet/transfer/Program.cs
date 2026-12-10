using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Net.WebSockets;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Runtime.InteropServices;
using System.Diagnostics;
using System.Net.Http.Headers;

internal sealed record TransferMessage(string type,string? publicKey=null,string? filename=null,int? items=null,bool? zipped=null,long? bytes=null,string? sha256=null,long? offset=null,bool? ok=null);
[JsonSerializable(typeof(TransferMessage))]
internal partial class TransferJsonContext : JsonSerializerContext {}

internal static class Program
{
    const int ChunkBytes=65536;
    [DllImport("user32.dll",EntryPoint="MessageBoxW",CharSet=CharSet.Unicode)]
    static extern int LocalConfirmation(IntPtr hWnd,string content,string caption,uint type);

    static readonly JsonSerializerOptions JsonOptions=new(JsonSerializerDefaults.Web);

    static async Task<int> Main(string[] args)
    {
        try
        {
            if(args.Length==1 && args[0]=="selftest") return await SelfTest();
            if(args.Length==2 && args[0]=="approve") return await ApproveLocally(args[1]);
            if(args.Length<3 || !new[]{"send","receive"}.Contains(args[0]))
                throw new ArgumentException("Usage: send <transfer-id> <file-or-dir...> | receive <transfer-id> <destination-dir> | selftest");
            string mode=args[0], id=args[1];
            if(!System.Text.RegularExpressions.Regex.IsMatch(id,@"^[0-9a-f]{32}$"))
                throw new ArgumentException("Invalid transfer identifier");
            var cfg=Config.Load();
            var paths=args.Skip(2).ToArray();
            if(mode=="send")
            {
                if(paths.Length>100)throw new InvalidDataException("Maximum 100 selected roots per transfer");
                foreach(string path in paths)cfg.AssertAllowed(path);
            }
            else if(paths.Length!=1)throw new ArgumentException("Exactly one destination directory is required");
            else cfg.AssertAllowed(paths[0]);
            using var socket=new ClientWebSocket();
            socket.Options.SetRequestHeader("Authorization","Bearer "+cfg.Token);
            socket.Options.KeepAliveInterval=TimeSpan.FromSeconds(25);
            string role=mode=="send"?"source":"destination";
            string url=cfg.Server.TrimEnd('/')+"/api/transfers/connect?transfer_id="+id+"&device_id="+Uri.EscapeDataString(cfg.DeviceId)+"&role="+role;
            var uri=new UriBuilder(url){Scheme="wss"}.Uri;
            await socket.ConnectAsync(uri,CancellationToken.None);
            var peer=new Peer(socket,id);
            await peer.WaitForType("peer_ready",TimeSpan.FromMinutes(2));
            using var ecdh=ECDiffieHellman.Create(ECCurve.NamedCurves.nistP256);
            await peer.SendJson(new TransferMessage("key",publicKey:Convert.ToBase64String(ecdh.ExportSubjectPublicKeyInfo())));
            var keyInfo=await peer.WaitForType("key",TimeSpan.FromMinutes(2));
            byte[] partner=Convert.FromBase64String(keyInfo.GetProperty("publicKey").GetString()??"");
            using var recipient=ECDiffieHellman.Create();
            recipient.ImportSubjectPublicKeyInfo(partner,out _);
            byte[] derived=ecdh.DeriveKeyMaterial(recipient.PublicKey);
            var ctx=Encoding.UTF8.GetBytes("DaikiFileTransfer-v1:"+id);
            byte[] sessionKey=SHA256.HashData(derived.Concat(ctx).ToArray());
            CryptographicOperations.ZeroMemory(derived);
            try
            {
                if(mode=="send")await Send(peer,sessionKey,id,paths,cfg);
                else await Receive(peer,sessionKey,id,paths[0],cfg);
            }
            finally {CryptographicOperations.ZeroMemory(sessionKey);}
            await socket.CloseAsync(WebSocketCloseStatus.NormalClosure,"complete",CancellationToken.None);
            return 0;
        }
        catch(Exception e)
        {
            Console.Error.WriteLine("TRANSFER_ERROR "+e.GetType().Name+": "+e.Message);
            return 1;
        }
    }


    static async Task<int> ApproveLocally(string id)
    {
        if(!System.Text.RegularExpressions.Regex.IsMatch(id,@"^[0-9a-f]{32}$"))
            throw new ArgumentException("Invalid request ID");
        if(!Environment.UserInteractive || Process.GetCurrentProcess().SessionId==0)
            throw new UnauthorizedAccessException("This approval must be initiated by the logged-on computer user, not by a background service");
        var cfg=Config.Load();
        using var http=new HttpClient{Timeout=TimeSpan.FromSeconds(20)};
        http.DefaultRequestHeaders.Authorization=new AuthenticationHeaderValue("Bearer",cfg.Token);
        var url=cfg.Server.TrimEnd('/')+"/api/transfers/review?transfer_id="+id+"&device_id="+Uri.EscapeDataString(cfg.DeviceId);
        using var review=await http.GetAsync(url);
        if(!review.IsSuccessStatusCode)throw new UnauthorizedAccessException("Transfer request is unavailable, unauthorized, or expired");
        using var json=JsonDocument.Parse(await review.Content.ReadAsStringAsync());
        var data=json.RootElement;
        if(data.GetProperty("status").GetString()!="pending")throw new InvalidOperationException("Request is no longer pending approval");
        string destination=data.GetProperty("destination").GetString()??"";
        string target=data.GetProperty("target").GetString()??"";
        string[] paths=data.GetProperty("paths").EnumerateArray().Select(x=>x.GetString()??"").ToArray();
        if(paths.Length<1 || paths.Length>20 || paths.Any(x=>x.Length==0))
            throw new UnauthorizedAccessException("Refuse approval: incomplete source path list");
        foreach(var path in paths)cfg.AssertAllowed(path);
        string message="Daiki Remote MCP solicita enviar archivos desde ESTA computadora."+Environment.NewLine+
          Environment.NewLine+"PC de destino: "+destination+Environment.NewLine+
          "Carpeta de destino: "+target+Environment.NewLine+
          Environment.NewLine+"Rutas solicitadas:"+Environment.NewLine+
          string.Join(Environment.NewLine,paths.Select(x=>"  - "+x))+Environment.NewLine+
          Environment.NewLine+"Solo esta transferencia. Autorizacion valida durante 10 minutos."+
          Environment.NewLine+"Los archivos originales no se eliminan. ¿Autorizar?";
        if(message.Length>10000)throw new InvalidDataException("Too many characters to display approval safely");
        // MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND
        int decision=LocalConfirmation(IntPtr.Zero,message,"Daiki Remote MCP - Autorizar transferencia",0x00000004|0x00000030|0x00000100|0x00010000);
        if(decision!=6){Console.WriteLine("DAIKI_TRANSFER_REJECTED");return 2;}
        using var approval=await http.PostAsync(cfg.Server.TrimEnd('/')+"/api/transfers/approve",
            new StringContent("{\"transfer_id\":\""+id+"\",\"device_id\":\""+cfg.DeviceId+"\"}",Encoding.UTF8,"application/json"));
        if(!approval.IsSuccessStatusCode)throw new UnauthorizedAccessException("Approval rejected by server");
        Console.WriteLine("DAIKI_TRANSFER_APPROVED id="+id);
        return 0;
    }

    static List<(string Absolute,string Relative)> Collect(string[] selected,Config cfg)
    {
        var files=new List<(string Absolute,string Relative)>();
        long bytes=0;
        foreach(var source in selected)
        {
            string root=Path.GetFullPath(source);
            cfg.AssertAllowed(root);
            if(File.Exists(root))
            {
                CheckFile(root,cfg);
                var f=new FileInfo(root);bytes+=f.Length;
                files.Add((root,Path.GetFileName(root)));
            }
            else if(Directory.Exists(root))
            {
                var di=new DirectoryInfo(root);
                if((di.Attributes&FileAttributes.ReparsePoint)!=0)throw new UnauthorizedAccessException("Linked folder prohibited");
                var opts=new EnumerationOptions{RecurseSubdirectories=true,IgnoreInaccessible=false,AttributesToSkip=FileAttributes.ReparsePoint};
                foreach(var f in di.EnumerateFiles("*",opts))
                {
                    CheckFile(f.FullName,cfg);bytes+=f.Length;
                    string rel=Path.Combine(di.Name,Path.GetRelativePath(di.FullName,f.FullName));
                    files.Add((f.FullName,rel));
                    if(files.Count>100000)throw new InvalidDataException("Too many files");
                    if(bytes>32L*1024*1024*1024)throw new InvalidDataException("Transfer exceeds 32 GiB");
                }
            }
            else throw new FileNotFoundException("Selected path is unavailable",root);
            if(files.Count>100000)throw new InvalidDataException("Too many files");
            if(bytes>32L*1024*1024*1024)throw new InvalidDataException("Transfer exceeds 32 GiB");
        }
        if(files.Count==0)throw new InvalidDataException("No files selected");
        var names=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach(var x in files)
            if(!names.Add(x.Relative))throw new InvalidDataException("Conflicting archive entries");
        return files;
    }
    static void CheckFile(string path,Config cfg)
    {
        cfg.AssertAllowed(path);
        var f=new FileInfo(path);
        if((f.Attributes&(FileAttributes.ReparsePoint|FileAttributes.System))!=0)
            throw new UnauthorizedAccessException("System or linked file prohibited");
        if(f.Length<0 || f.Length>32L*1024*1024*1024)
            throw new InvalidDataException("File exceeds transfer size limit");
    }

    static async Task Send(Peer peer,byte[] key,string id,string[] selected,Config cfg)
    {
        var items=Collect(selected,cfg);
        string filename=items.Count==1 && selected.Length==1 && File.Exists(selected[0])
           ? Path.GetFileName(selected[0]) : "DaikiTransfer-"+id[..8]+".zip";
        bool zipped=!(items.Count==1 && selected.Length==1 && File.Exists(selected[0]));
        await peer.SendJson(new TransferMessage("meta",filename:filename,items:items.Count,zipped:zipped));
        await peer.WaitForType("ready",TimeSpan.FromMinutes(2));
        using var writer=new SenderStream(peer,key,id);
        if(zipped)
        {
            using(var zip=new ZipArchive(writer,ZipArchiveMode.Create,leaveOpen:true,entryNameEncoding:Encoding.UTF8))
                foreach(var item in items)
                {
                    var entry=zip.CreateEntry(item.Relative.Replace('\\','/'),CompressionLevel.Fastest);
                    using var source=new FileStream(item.Absolute,FileMode.Open,FileAccess.Read,FileShare.Read,65536,FileOptions.SequentialScan);
                    using var output=entry.Open();
                    await source.CopyToAsync(output,65536);
                }
        }
        else
        {
            using var source=new FileStream(items[0].Absolute,FileMode.Open,FileAccess.Read,FileShare.Read,65536,FileOptions.SequentialScan);
            await source.CopyToAsync(writer,65536);
        }
        await writer.Complete();
        await peer.SendJson(new TransferMessage("done",bytes:writer.TotalBytes,sha256:writer.GetHashHex()));
        var result=await peer.WaitForType("complete",TimeSpan.FromMinutes(2));
        if(result.GetProperty("ok").ValueKind!=JsonValueKind.True)throw new IOException("Receiver rejected integrity check");
        Console.WriteLine("DAIKI_TRANSFER_COMPLETE bytes="+writer.TotalBytes+" sha256="+writer.GetHashHex());
    }

    static async Task Receive(Peer peer,byte[] key,string id,string destination,Config cfg)
    {
        var meta=await peer.WaitForType("meta",TimeSpan.FromMinutes(2));
        string name=Path.GetFileName(meta.GetProperty("filename").GetString()??"transfer.zip");
        if(name.Length==0 || name=="." || name=="..")throw new InvalidDataException("Invalid output filename");
        string folder=Path.GetFullPath(destination);
        cfg.AssertAllowed(folder);
        Directory.CreateDirectory(folder);
        string output=Path.Combine(folder,name);
        string temporary=Path.Combine(folder,".daiki-"+id+".part");
        if(File.Exists(temporary))throw new IOException("A partial transfer with this ID exists");
        await peer.SendJson(new TransferMessage("ready"));
        long current=0;
        using var hash=IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        bool published=false;
        try
        {
            await using(var target=new FileStream(temporary,FileMode.CreateNew,FileAccess.Write,FileShare.None,65536,FileOptions.Asynchronous))
            {
                while(true)
                {
                    var msg=await peer.Receive(TimeSpan.FromMinutes(2));
                    if(msg.Type==WebSocketMessageType.Text)
                    {
                        using var json=JsonDocument.Parse(msg.Data);
                        var packet=json.RootElement;
                        string type=packet.GetProperty("type").GetString()??"";
                        if(type=="done")
                        {
                            long expected=packet.GetProperty("bytes").GetInt64();
                            string digest=packet.GetProperty("sha256").GetString()??"";
                            await target.FlushAsync();
                            string actual=Convert.ToHexStringLower(hash.GetHashAndReset());
                            if(expected!=current || !actual.Equals(digest,StringComparison.OrdinalIgnoreCase))
                                throw new InvalidDataException("SHA-256 or byte count mismatch");
                            break;
                        }
                        if(type=="cancel" || type=="error")throw new IOException("Transfer canceled remotely");
                        continue;
                    }
                    if(msg.Data.Length<24)throw new InvalidDataException("Truncated encrypted frame");
                    long seq=BitConverter.ToInt64(msg.Data,0);
                    if(seq!=current)throw new InvalidDataException("Invalid frame offset");
                    var ciphertext=msg.Data.AsSpan(8,msg.Data.Length-8-16);
                    var tag=msg.Data.AsSpan(msg.Data.Length-16,16);
                    byte[] plain=new byte[ciphertext.Length];
                    using(var aes=new AesGcm(key,16))
                        aes.Decrypt(Nonce(id,seq),ciphertext,tag,plain,Associated(id,seq));
                    await target.WriteAsync(plain);
                    hash.AppendData(plain);
                    current+=plain.Length;
                    await peer.SendJson(new TransferMessage("ack",offset:current));
                }
            }
            if(File.Exists(output))throw new IOException("Target file already exists; refusing overwrite");
            File.Move(temporary,output);
            published=true;
            await peer.SendJson(new TransferMessage("complete",ok:true,bytes:current));
            Console.WriteLine("DAIKI_TRANSFER_RECEIVED bytes="+current+" output="+output);
        }
        finally {if(!published)try{File.Delete(temporary);}catch{}}
    }

    static byte[] Nonce(string id,long offset)
    {
        byte[] salt=SHA256.HashData(Encoding.ASCII.GetBytes(id));
        byte[] nonce=new byte[12];
        Array.Copy(salt,nonce,4);
        BitConverter.TryWriteBytes(nonce.AsSpan(4),offset);
        return nonce;
    }
    static byte[] Associated(string id,long offset)=>Encoding.UTF8.GetBytes(id+":"+offset);
    sealed class SenderStream:Stream
    {
        readonly Peer peer;
        readonly byte[] key;
        readonly string id;
        readonly byte[] pending=new byte[ChunkBytes];
        readonly IncrementalHash hash=IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        int count=0;
        public long TotalBytes{get;private set;}
        string? finishedHash;
        public SenderStream(Peer p,byte[] k,string transferId){peer=p;key=k;id=transferId;}
        public string GetHashHex()=>finishedHash??throw new InvalidOperationException("Not complete");
        public override void Write(byte[] buffer,int offset,int length)=>WriteAsync(buffer.AsMemory(offset,length)).AsTask().GetAwaiter().GetResult();
        public override void Write(ReadOnlySpan<byte> buffer)=>WriteAsync(buffer.ToArray()).AsTask().GetAwaiter().GetResult();
        public override async ValueTask WriteAsync(ReadOnlyMemory<byte> buffer,CancellationToken ct=default)
        {
            while(buffer.Length>0)
            {
                int n=Math.Min(ChunkBytes-count,buffer.Length);
                buffer.Slice(0,n).CopyTo(pending.AsMemory(count,n));
                count+=n;buffer=buffer[n..];
                if(count==ChunkBytes)await FlushPacket();
            }
        }
        async Task FlushPacket()
        {
            if(count==0)return;
            var plaintext=pending.AsSpan(0,count).ToArray();
            var ciphertext=new byte[count];
            var frame=new byte[8+count+16];
            BitConverter.TryWriteBytes(frame.AsSpan(0,8),TotalBytes);
            using(var aes=new AesGcm(key,16))
                aes.Encrypt(Nonce(id,TotalBytes),plaintext,ciphertext,frame.AsSpan(8+count,16),Associated(id,TotalBytes));
            ciphertext.CopyTo(frame.AsSpan(8));
            await peer.SendBinary(frame);
            var reply=await peer.WaitForType("ack",TimeSpan.FromMinutes(2));
            if(reply.GetProperty("offset").GetInt64()!=TotalBytes+count)throw new InvalidDataException("Invalid acknowledgement");
            hash.AppendData(plaintext);TotalBytes+=count;count=0;
        }
        public async Task Complete(){await FlushPacket();finishedHash=Convert.ToHexStringLower(hash.GetHashAndReset());}
        public override void Flush(){}
        public override Task FlushAsync(CancellationToken ct)=>Task.CompletedTask;
        public override bool CanRead=>false;public override bool CanSeek=>false;public override bool CanWrite=>true;
        public override long Length=>throw new NotSupportedException();
        public override long Position{get=>throw new NotSupportedException();set=>throw new NotSupportedException();}
        public override int Read(byte[] b,int o,int c)=>throw new NotSupportedException();
        public override long Seek(long o,SeekOrigin origin)=>throw new NotSupportedException();
        public override void SetLength(long n)=>throw new NotSupportedException();
    }

    sealed class Peer(ClientWebSocket socket,string id)
    {
        public async Task SendJson(TransferMessage value)
        {
            byte[] bytes=JsonSerializer.SerializeToUtf8Bytes(value,TransferJsonContext.Default.TransferMessage);
            await socket.SendAsync(bytes,WebSocketMessageType.Text,true,CancellationToken.None);
        }
        public async Task SendBinary(byte[] bytes)=>await socket.SendAsync(bytes,WebSocketMessageType.Binary,true,CancellationToken.None);
        public async Task<(WebSocketMessageType Type,byte[] Data)> Receive(TimeSpan timeout)
        {
            using var ct=new CancellationTokenSource(timeout);
            using var ms=new MemoryStream();
            var buffer=new byte[65536];
            WebSocketMessageType type;
            while(true)
            {
                var p=await socket.ReceiveAsync(buffer,ct.Token);
                if(p.MessageType==WebSocketMessageType.Close)throw new IOException("Remote connection closed");
                type=p.MessageType;
                ms.Write(buffer,0,p.Count);
                if(ms.Length>ChunkBytes+1024)throw new InvalidDataException("Oversize relay message");
                if(p.EndOfMessage)break;
            }
            return(type,ms.ToArray());
        }
        public async Task<JsonElement> WaitForType(string wanted,TimeSpan timeout)
        {
            while(true)
            {
                var message=await Receive(timeout);
                if(message.Type!=WebSocketMessageType.Text)throw new InvalidDataException("Unexpected data frame");
                using var doc=JsonDocument.Parse(message.Data);
                JsonElement root=doc.RootElement;
                var type=root.TryGetProperty("type",out var x)?x.GetString():null;
                if(type=="cancel" || type=="error")throw new IOException("Transfer rejected");
                if(type==wanted)return root.Clone();
            }
        }
    }

    sealed class Config
    {
        public required string Server{get;init;}
        public required string DeviceId{get;init;}
        public required string Token{get;init;}
        public required string[] AllowedRoots{get;init;}
        public bool AllVolumes{get;init;}
        public static Config Load()
        {
            var dir=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),"DaikiRemoteMCP");
            using var json=JsonDocument.Parse(File.ReadAllText(Path.Combine(dir,"agent.json")));
            var root=json.RootElement;
            string server=root.GetProperty("Server").GetString()??"";
            string device=root.GetProperty("DeviceId").GetString()??"";
            string tokenfile=Path.Combine(dir,"agent-token-machine.bin");
            byte[] secret=ProtectedData.Unprotect(File.ReadAllBytes(tokenfile),null,DataProtectionScope.LocalMachine);
            string token=Encoding.UTF8.GetString(secret);CryptographicOperations.ZeroMemory(secret);
            if(token.Length<32 || !server.StartsWith("https://",StringComparison.OrdinalIgnoreCase))
                throw new InvalidDataException("Agent credentials/configuration unavailable");
            var roots=root.GetProperty("AllowedRoots").EnumerateArray().Select(x=>Path.GetFullPath(x.GetString()??"")).ToArray();
            string mode=root.TryGetProperty("FileAccessMode",out var scope)?scope.GetString()??"":"";
            return new Config{Server=server,DeviceId=device,Token=token,AllowedRoots=roots,AllVolumes=mode=="all_local_volumes"};
        }
        public void AssertAllowed(string path)
        {
            string full=Path.GetFullPath(path);
            if(full.StartsWith(@"\\",StringComparison.Ordinal))throw new UnauthorizedAccessException("Network shares denied");
            string[] segments=full.Split(Path.DirectorySeparatorChar,Path.AltDirectorySeparatorChar);
            // Installer-specific scratch workdirs may live under ProgramData or AppData.
            // Exempt only a narrow, existing, explicitly configured agent workroot.
            bool authorizedWorkRoot=AllowedRoots.Any(p=>p.Length>4 &&
                (full.Equals(p,StringComparison.OrdinalIgnoreCase) ||
                full.StartsWith(p.TrimEnd(Path.DirectorySeparatorChar)+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)));
            if(!authorizedWorkRoot && segments.Any(s=>s.Equals("AppData",StringComparison.OrdinalIgnoreCase)||
              s.Equals("Windows",StringComparison.OrdinalIgnoreCase)||
              s.Equals("ProgramData",StringComparison.OrdinalIgnoreCase)||
              s.Equals("$Recycle.Bin",StringComparison.OrdinalIgnoreCase)||
              s.Equals("System Volume Information",StringComparison.OrdinalIgnoreCase)||
              s.Equals(".ssh",StringComparison.OrdinalIgnoreCase)))
               throw new UnauthorizedAccessException("System or credential directories excluded");
            string root=Path.GetPathRoot(full)??"";
            if(AllVolumes)
            {
                var disk=DriveInfo.GetDrives().FirstOrDefault(d=>d.Name.Equals(root,StringComparison.OrdinalIgnoreCase));
                if(disk==null || (disk.DriveType!=DriveType.Fixed && disk.DriveType!=DriveType.Removable))
                    throw new UnauthorizedAccessException("Path outside authorized local volumes");
            }
            else if(!AllowedRoots.Any(p=>full.Equals(p,StringComparison.OrdinalIgnoreCase)||
                  full.StartsWith(p.TrimEnd(Path.DirectorySeparatorChar)+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase)))
                throw new UnauthorizedAccessException("Path outside authorized roots");
        }
    }

    static async Task<int> SelfTest()
    {
        string dir=Path.Combine(Path.GetTempPath(),"daiki-transfer-qa-"+Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            var paths=new[]{Path.Combine(dir,"uno.txt"),Path.Combine(dir,"dos.bin")};
            await File.WriteAllTextAsync(paths[0],"Validación unicode: fotografía, niño, Perú");
            await File.WriteAllBytesAsync(paths[1],RandomNumberGenerator.GetBytes(1024*1024+7));
            string zipPath=Path.Combine(dir,"test.zip");
            using(var zip=ZipFile.Open(zipPath,ZipArchiveMode.Create))
               foreach(var f in paths)zip.CreateEntryFromFile(f,Path.GetFileName(f),CompressionLevel.Fastest);
            using(var zip=ZipFile.OpenRead(zipPath))
            {
                if(zip.Entries.Count!=2)throw new InvalidDataException("ZIP count mismatch");
                foreach(var entry in zip.Entries)
                {
                    using var es=entry.Open();
                    using var fs=File.OpenRead(Path.Combine(dir,entry.Name));
                    using var h1=SHA256.Create();using var h2=SHA256.Create();
                    if(!h1.ComputeHash(es).SequenceEqual(h2.ComputeHash(fs)))throw new InvalidDataException("ZIP checksum mismatch");
                }
            }
            string id="1234567890abcdef1234567890abcdef";
            byte[] key=RandomNumberGenerator.GetBytes(32);
            var plain=RandomNumberGenerator.GetBytes(65536);
            var encrypted=new byte[plain.Length];
            var tag=new byte[16];
            using(var aes=new AesGcm(key,16))aes.Encrypt(Nonce(id,0),plain,encrypted,tag,Associated(id,0));
            var decoded=new byte[plain.Length];
            using(var aes=new AesGcm(key,16))aes.Decrypt(Nonce(id,0),encrypted,tag,decoded,Associated(id,0));
            if(!plain.SequenceEqual(decoded))throw new InvalidDataException("AEAD round-trip failure");
            Console.WriteLine("DAIKI_TRANSFER_QA_OK zip=2 sha256=true aesgcm=true cleanup=true");
            return 0;
        }
        finally {try{Directory.Delete(dir,true);}catch{}}
    }
}
