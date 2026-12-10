using System.Drawing;
using System.Drawing.Imaging;
using System.Net.WebSockets;
using System.Runtime.InteropServices;
using System.Text.Json;
internal static class Program{
 [DllImport("user32.dll")] static extern int GetSystemMetrics(int id);
 [DllImport("kernel32.dll")] static extern IntPtr GetConsoleWindow();
 [DllImport("user32.dll",SetLastError=true)] static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int width,int height,uint flags);
 [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr hwnd);
 [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr hwnd, IntPtr hdc);
 [DllImport("gdi32.dll",SetLastError=true)] [return:MarshalAs(UnmanagedType.Bool)] static extern bool BitBlt(IntPtr dest,int x,int y,int w,int h,IntPtr src,int sx,int sy,uint code);
 static byte[] Capture(){
  int width=GetSystemMetrics(0),height=GetSystemMetrics(1);
  if(width<256||height<200||width>16384||height>16384)throw new InvalidOperationException("Interactive desktop unavailable");
  using var orig=new Bitmap(width,height,PixelFormat.Format24bppRgb);
  IntPtr screen=GetDC(IntPtr.Zero);
  if(screen==IntPtr.Zero)throw new InvalidOperationException("No interactive device context");
  try{
    using var g=Graphics.FromImage(orig);
    IntPtr target=g.GetHdc();
    try{if(!BitBlt(target,0,0,width,height,screen,0,0,0x00CC0020))throw new InvalidOperationException("BitBlt error "+Marshal.GetLastWin32Error());}
    finally{g.ReleaseHdc(target);}
  }finally{ReleaseDC(IntPtr.Zero,screen);}
  int w=Math.Min(1024,width),h=Math.Max(1,(int)Math.Ceiling((double)w*height/width));
  using var small=new Bitmap(w,h);
  using(var g=Graphics.FromImage(small)){g.InterpolationMode=System.Drawing.Drawing2D.InterpolationMode.HighQualityBilinear;g.DrawImage(orig,0,0,w,h);}
  using var memory=new MemoryStream();
  var codec=ImageCodecInfo.GetImageEncoders().First(x=>x.MimeType=="image/jpeg");
  using var ep=new EncoderParameters(1);
  ep.Param[0]=new EncoderParameter(System.Drawing.Imaging.Encoder.Quality,65L);
  small.Save(memory,codec,ep);
  if(memory.Length<100||memory.Length>786432)throw new InvalidOperationException("JPEG size");
  return memory.ToArray();
 }
 static async Task<int> Main(string[] args){
  if(args.Length==1 && args[0]=="--selftest"){var b=Capture();if(b[0]!=255||b[1]!=216||b[2]!=255)return 6;Console.WriteLine("SCREENHOST_JPEG_OK bytes="+b.Length+" dims="+GetSystemMetrics(0)+"x"+GetSystemMetrics(1));return 0;}
  if(args.Length!=4||args[0]!="--host")return 2;
  string origin=args[1],room=args[2],token=args[3];
  if(!Uri.TryCreate(origin,UriKind.Absolute,out var uri)||uri.Scheme!="wss"||!uri.Host.EndsWith((Environment.GetEnvironmentVariable("DAIKI_SCREEN_RELAY_SUFFIX") ?? ".example.invalid"),StringComparison.OrdinalIgnoreCase)||!System.Text.RegularExpressions.Regex.IsMatch(room,"^[a-f0-9]{32}$")||!System.Text.RegularExpressions.Regex.IsMatch(token,"^[a-f0-9]{64}$"))return 3;
  Uri endpoint=new UriBuilder(uri){Path="/api/screen/connect",Query="room="+room+"&role=host&token="+token}.Uri;
  // A visible and closable indicator is mandatory for every screen session.
  Console.Title="DAIKI REMOTE MCP - COMPARTIENDO PANTALLA";
  Console.ForegroundColor=ConsoleColor.White;
  Console.WriteLine("DAIKI REMOTE MCP | PANTALLA COMPARTIDA");
  Console.WriteLine("Solo lectura. Las capturas se envian exclusivamente al visor autorizado.");
  Console.WriteLine("CIERRA ESTA VENTANA PARA DETENER EL ACCESO A LA PANTALLA.");
  Console.WriteLine("La sesion finaliza automaticamente antes de 30 minutos.");
  try{Console.SetWindowSize(Math.Min(74,Console.LargestWindowWidth),Math.Min(8,Console.LargestWindowHeight));}catch{}
  var window=GetConsoleWindow();if(window!=IntPtr.Zero)SetWindowPos(window,new IntPtr(-1),20,20,750,155,0x0040);
  using var timeout=new CancellationTokenSource(TimeSpan.FromMinutes(30));
  try{
   using var ws=new ClientWebSocket();
   ws.Options.KeepAliveInterval=TimeSpan.FromSeconds(40);
   await ws.ConnectAsync(endpoint,timeout.Token);
   bool viewer=false,hadViewer=false;
   DateTimeOffset leftAt=DateTimeOffset.UtcNow;
   var receiver=Task.Run(async ()=>{
    var buffer=new byte[8192];
    while(ws.State==WebSocketState.Open&&!timeout.IsCancellationRequested){
     var m=await ws.ReceiveAsync(buffer,timeout.Token);
     if(m.MessageType==WebSocketMessageType.Close)break;
     if(m.MessageType!=WebSocketMessageType.Text||m.Count>4096||!m.EndOfMessage)continue;
     try{
      using var d=JsonDocument.Parse(buffer.AsMemory(0,m.Count));
      string type=d.RootElement.TryGetProperty("type",out var t)?t.GetString()??"":"";
      string role=d.RootElement.TryGetProperty("role",out var r)?r.GetString()??"":"";
      if(type=="peer_joined"&&role=="viewer"){viewer=true;hadViewer=true;}
      if(type=="peer_left"&&role=="viewer"){viewer=false;leftAt=DateTimeOffset.UtcNow;}
      if(type=="stop")break;
     }catch(JsonException){}
    }
   },timeout.Token);
   var sentAt=DateTimeOffset.MinValue;
   while(ws.State==WebSocketState.Open&&!receiver.IsCompleted&&!timeout.IsCancellationRequested){
    if(hadViewer&&!viewer&&DateTimeOffset.UtcNow-leftAt>TimeSpan.FromSeconds(30))break;
    if(viewer&&DateTimeOffset.UtcNow-sentAt>=TimeSpan.FromSeconds(10)){
     var jpeg=Capture();
     await ws.SendAsync(jpeg,WebSocketMessageType.Binary,true,timeout.Token);
     sentAt=DateTimeOffset.UtcNow;
    }
    await Task.Delay(200,timeout.Token);
   }
   if(ws.State==WebSocketState.Open)try{await ws.CloseAsync(WebSocketCloseStatus.NormalClosure,"viewer_closed",CancellationToken.None);}catch{}
   return 0;
  }catch(OperationCanceledException){return 0;}catch(Exception e){Console.Error.WriteLine(e.GetType().Name+":"+e.Message);return 5;}
 }
}