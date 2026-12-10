// Daiki Remote 1: owner-authorized Chrome Native Messaging bridge.
// Local clients must know a restricted enrollment token; Chrome applies its own
// native-host allowed_origins and explicit profile authorization.
using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.IO.Pipes;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

internal static class Program
{
    private const int MaxRequestBytes = 1024 * 1024, MaxResponseBytes = 16 * 1024 * 1024;
    private static bool ValidAlias(string? s) => !string.IsNullOrWhiteSpace(s) &&
        Regex.IsMatch(s, @"^[a-zA-Z0-9_-]{1,40}$", RegexOptions.CultureInvariant);
    private static string PipeName(string alias) => "DaikiRemoteChromeBridge-" + alias.ToLowerInvariant();
    private static string TokenFile() => Environment.GetEnvironmentVariable("DAIKI_BRIDGE_TOKEN_FILE") is { Length: > 0 } p ? p :
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData), "DaikiRemoteMCP", "chrome-bridge", "bridge.token");

    private static bool ValidOrigin(string origin)
    {
        Match match = Regex.Match(origin, @"^chrome-extension://([a-p]{32})/$", RegexOptions.CultureInvariant);
        if (!match.Success) return false;
        string? required = Environment.GetEnvironmentVariable("DAIKI_CHROME_EXTENSION_ID");
        // Chrome independently enforces the native-host manifest's allowed_origins.
        return string.IsNullOrWhiteSpace(required) || match.Groups[1].Value == required;
    }

    private static bool Authenticated(JsonElement request)
    {
        if (!request.TryGetProperty("auth", out JsonElement provided) || provided.ValueKind != JsonValueKind.String) return false;
        string? candidate = provided.GetString();
        if (string.IsNullOrWhiteSpace(candidate) || candidate.Length > 4096) return false;
        string expected;
        try { expected = File.ReadAllText(TokenFile(), Encoding.UTF8).Trim(); }
        catch { return false; }
        byte[] a = Encoding.UTF8.GetBytes(candidate), b = Encoding.UTF8.GetBytes(expected);
        return a.Length == b.Length && b.Length >= 32 && CryptographicOperations.FixedTimeEquals(a,b);
    }

    private static string SafeError(Exception e) => e switch
    {
        EndOfStreamException => "pipe_closed",
        OperationCanceledException => "request_timeout",
        IOException => "pipe_transport_failure",
        JsonException => "invalid_json",
        InvalidDataException => "invalid_frame",
        UnauthorizedAccessException => "permission_denied",
        _ => "bridge_operation_failed"
    };

    private static byte[] Error(string description) => Encoding.UTF8.GetBytes("{\"ok\":false,\"error\":\"" + description + "\"}");

    private static byte[] Forward(JsonElement request, long id)
    {
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            writer.WriteStartObject();
            foreach (JsonProperty property in request.EnumerateObject())
                if (property.Name != "auth" && property.Name != "rid") property.WriteTo(writer);
            writer.WriteNumber("rid", id);
            writer.WriteEndObject();
        }
        return stream.ToArray();
    }

    private static async Task<byte[]> ReadFrame(Stream source, int max, CancellationToken ct)
    {
        byte[] header = new byte[4];
        await source.ReadExactlyAsync(header,ct);
        int size = BinaryPrimitives.ReadInt32LittleEndian(header);
        if (size < 2 || size > max) throw new InvalidDataException();
        byte[] data = new byte[size];
        await source.ReadExactlyAsync(data,ct);
        return data;
    }

    private static async Task WriteFrame(Stream target, byte[] data, CancellationToken ct)
    {
        if (data.Length < 2 || data.Length > MaxResponseBytes) throw new InvalidDataException();
        byte[] header = new byte[4];
        BinaryPrimitives.WriteInt32LittleEndian(header,data.Length);
        await target.WriteAsync(header,ct);
        await target.WriteAsync(data,ct);
        await target.FlushAsync(ct);
    }

    public static async Task<int> Main(string[] args)
    {
        try
        {
            if (args.Length > 0 && args[0]=="cli") return await Cli(args);
            string origin = args.Length > 0 && args[0]=="native" ? (args.Length>1?args[1]:"") :
                (args.Length>0?args[0]:"");
            if (!ValidOrigin(origin))
            {
                Console.Error.WriteLine("DaikiChromeBridge: authorized Chrome native or cli subcommand required");
                return 2;
            }
            using var host = new NativeHost(Console.OpenStandardInput(),Console.OpenStandardOutput());
            await host.Run();
            return 0;
        }
        catch(Exception e){Console.Error.WriteLine("DaikiChromeBridge: "+SafeError(e));return 1;}
    }

    private static async Task<int> Cli(string[] args)
    {
        if (args.Length<3 || !ValidAlias(args[1]))
        {
            Console.Error.WriteLine("DaikiChromeBridge: Usage: DaikiChromeBridge cli <profile> <json|@json-file>");
            return 2;
        }
        string content = args[2].StartsWith('@') ? await File.ReadAllTextAsync(args[2][1..]) : args[2];
        using var doc = JsonDocument.Parse(content);
        if (doc.RootElement.ValueKind!=JsonValueKind.Object || !doc.RootElement.TryGetProperty("op",out var op) ||
            op.ValueKind!=JsonValueKind.String) throw new InvalidDataException();
        string token=(await File.ReadAllTextAsync(TokenFile())).Trim();
        if (token.Length<32) throw new InvalidDataException();
        using var data=new MemoryStream();
        using (var writer=new Utf8JsonWriter(data))
        {
            writer.WriteStartObject();
            writer.WriteString("auth",token);
            foreach(var property in doc.RootElement.EnumerateObject())
                if (property.Name!="auth") property.WriteTo(writer);
            writer.WriteEndObject();
        }
        using var pipe=new NamedPipeClientStream(".",PipeName(args[1]),PipeDirection.InOut,PipeOptions.Asynchronous);
        using var timeout=new CancellationTokenSource(TimeSpan.FromSeconds(75));
        await pipe.ConnectAsync(timeout.Token);
        await WriteFrame(pipe,data.ToArray(),timeout.Token);
        byte[] reply=await ReadFrame(pipe,MaxResponseBytes,timeout.Token);
        using var response=JsonDocument.Parse(reply);
        bool ok=response.RootElement.TryGetProperty("ok",out var status)&&status.ValueKind==JsonValueKind.True;
        Console.WriteLine(Encoding.UTF8.GetString(reply));
        return ok?0:1;
    }

    private sealed class NativeHost(Stream input,Stream output):IDisposable
    {
        private readonly CancellationTokenSource lifetime=new();
        private readonly SemaphoreSlim writerLock=new(1,1);
        private readonly ConcurrentDictionary<long,TaskCompletionSource<byte[]>> requests=new();
        private Task? server;
        private long next=100;
        private string? alias;

        public async Task Run()
        {
            try
            {
                while(!lifetime.IsCancellationRequested)
                {
                    byte[] packet;
                    try{packet=await ReadFrame(input,MaxRequestBytes,lifetime.Token);}
                    catch(EndOfStreamException){break;}
                    using var doc=JsonDocument.Parse(packet);
                    JsonElement root=doc.RootElement;
                    if(root.ValueKind!=JsonValueKind.Object)continue;
                    if(root.TryGetProperty("type",out var type) && type.ValueKind==JsonValueKind.String &&
                        type.GetString()=="hello")
                    {
                        if(alias!=null)continue;
                        string? requested=root.TryGetProperty("alias",out var a)&&a.ValueKind==JsonValueKind.String?a.GetString():null;
                        if(!ValidAlias(requested))continue;
                        alias=requested!.ToLowerInvariant();
                        server=Listen(alias,lifetime.Token);
                    }
                    else if(root.TryGetProperty("rid",out var rid)&&rid.ValueKind==JsonValueKind.Number&&rid.TryGetInt64(out long id)
                        &&requests.TryRemove(id,out var waiter)) waiter.TrySetResult(packet);
                }
            }
            finally
            {
                lifetime.Cancel();
                foreach(var pending in requests)pending.Value.TrySetCanceled();
                if(server!=null)try{await server.WaitAsync(TimeSpan.FromSeconds(2));}catch{}
            }
        }

        private async Task Listen(string profile,CancellationToken ct)
        {
            while(!ct.IsCancellationRequested)
            {
                NamedPipeServerStream? waiting=null;
                try
                {
                    waiting=new NamedPipeServerStream(PipeName(profile),PipeDirection.InOut,8,
                        PipeTransmissionMode.Byte,PipeOptions.Asynchronous);
                    await waiting.WaitForConnectionAsync(ct);
                    var client=waiting;
                    waiting=null;
                    _=Task.Run(()=>Service(client,ct),CancellationToken.None);
                }
                catch(OperationCanceledException)when(ct.IsCancellationRequested){break;}
                catch(Exception)when(!ct.IsCancellationRequested){await Task.Delay(200,ct);}
                finally{waiting?.Dispose();}
            }
        }

        private async Task Service(NamedPipeServerStream client,CancellationToken ct)
        {
            using(client)
            {
                byte[] response;
                try
                {
                    byte[] bytes=await ReadFrame(client,MaxRequestBytes,ct);
                    using var doc=JsonDocument.Parse(bytes);
                    JsonElement root=doc.RootElement;
                    if(root.ValueKind!=JsonValueKind.Object || !Authenticated(root))response=Error("bridge_auth_denied");
                    else if(!root.TryGetProperty("op",out var op)||op.ValueKind!=JsonValueKind.String)
                        response=Error("invalid_command");
                    else
                    {
                        long id=Interlocked.Increment(ref next);
                        var wait=new TaskCompletionSource<byte[]>(TaskCreationOptions.RunContinuationsAsynchronously);
                        if(!requests.TryAdd(id,wait)) throw new InvalidOperationException();
                        try
                        {
                            byte[] forwarded=Forward(root,id);
                            await writerLock.WaitAsync(ct);
                            try{await WriteFrame(output,forwarded,ct);}
                            finally{writerLock.Release();}
                            response=await wait.Task.WaitAsync(TimeSpan.FromSeconds(65),ct);
                        }
                        finally{requests.TryRemove(id,out _);}
                    }
                }
                catch(Exception ex){response=Error(SafeError(ex));}
                try{await WriteFrame(client,response,ct);}catch{}
            }
        }
        public void Dispose(){lifetime.Cancel();lifetime.Dispose();writerLock.Dispose();}
    }
}
