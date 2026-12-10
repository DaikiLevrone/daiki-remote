"""Isolated Windows QA for the Daiki Chrome native host. Never touches installed services."""
import json, os, queue, subprocess, struct, sys, tempfile, threading, time, uuid
from pathlib import Path

exe = Path(sys.argv[1]) if len(sys.argv)>1 else Path(__file__).resolve().parents[1]/".artifacts"/"unsigned"/"DaikiChromeBridge.exe"
assert exe.is_file(), f"missing executable: {exe}"
origin="chrome-extension://gbdnoekimjdmicfhajmbdinffmanmmfn/"
profile="qa_"+uuid.uuid4().hex[:10]

def frame(obj):
 raw=json.dumps(obj,separators=(",",":")).encode("utf-8")
 assert len(raw)<1024*1024
 return struct.pack("<I",len(raw))+raw

def readexact(fd,size):
 out=b""
 while len(out)<size:
  segment=fd.read(size-len(out))
  if not segment:raise EOFError("native host stdout closed")
  out+=segment
 return out

def decode(fd):
 length=struct.unpack("<I",readexact(fd,4))[0]
 assert 2<=length<1024*1024,length
 return json.loads(readexact(fd,length))

def run_cli(env,op):
 return subprocess.Popen([str(exe),"cli",profile,json.dumps({"op":op})],env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)

with tempfile.TemporaryDirectory(prefix="daiki-bridge-qa-") as folder:
 token_file=Path(folder)/"bridge.token"
 wrong_file=Path(folder)/"wrong.token"
 token_file.write_text("a"*64,encoding="ascii")
 wrong_file.write_text("b"*64,encoding="ascii")
 base_env=os.environ.copy()
 base_env["DAIKI_BRIDGE_TOKEN_FILE"]=str(token_file)
 base_env["DAIKI_CHROME_EXTENSION_ID"]="gbdnoekimjdmicfhajmbdinffmanmmfn"
 native=subprocess.Popen([str(exe),origin],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,env=base_env,bufsize=0)
 q=queue.Queue()
 def receive():
  try:
   while True:q.put(("frame",decode(native.stdout)))
  except Exception as exc:q.put(("closed",str(exc)))
 threading.Thread(target=receive,daemon=True).start()
 try:
  native.stdin.write(frame({"type":"hello","alias":profile,"version":"0.6.31"}))
  native.stdin.flush()
  time.sleep(.25)
  client=run_cli(base_env,"health_check")
  kind,cmd=q.get(timeout=12)
  assert kind=="frame" and cmd["op"]=="health_check" and isinstance(cmd["rid"],int),cmd
  assert "auth" not in cmd,"bridge token leaked to Chrome"
  native.stdin.write(frame({"rid":cmd["rid"],"ok":True,"data":{"qa_native":True}}));native.stdin.flush()
  out,err=client.communicate(timeout=15)
  assert client.returncode==0 and json.loads(out)["data"]["qa_native"] is True,(client.returncode,err[:180])
  print("NATIVE_PIPE_FORWARD_QA=PASS")

  bad_env=base_env.copy()
  bad_env["DAIKI_BRIDGE_TOKEN_FILE"]=str(wrong_file)
  bad_client=run_cli(bad_env,"health_check")
  out,err=bad_client.communicate(timeout=15)
  answer=json.loads(out)
  assert bad_client.returncode==1 and answer["error"]=="bridge_auth_denied",(bad_client.returncode,out[:150],err[:180])
  print("AUTH_DENIED_WRONG_TOKEN=PASS")

  third=run_cli(base_env,"status")
  kind,cmd=q.get(timeout=12)
  assert kind=="frame" and cmd["op"]=="status" and "auth" not in cmd
  native.stdin.write(frame({"rid":cmd["rid"],"ok":False,"error":"qa_rejected_by_browser"}));native.stdin.flush()
  out,err=third.communicate(timeout=15)
  assert third.returncode==1 and json.loads(out)["error"]=="qa_rejected_by_browser"
  print("BROWSER_DENIAL_PROPAGATED=PASS")

  unauthorized_origin=subprocess.run([str(exe),"http://localhost/"],capture_output=True,text=True,timeout=6)
  assert unauthorized_origin.returncode!=0
  print("UNTRUSTED_ORIGIN_REJECTED=PASS")
 finally:
  try:native.stdin.close()
  except Exception:pass
  try:native.wait(timeout=5)
  except subprocess.TimeoutExpired:native.kill();native.wait(timeout=5)
  print("NATIVE_HOST_CLEAN_EXIT="+str(native.returncode))
