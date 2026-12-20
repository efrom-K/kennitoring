"""E2E the real release binary over local HTTPS and an isolated libvirt CLI fixture."""
import json, os, re, socket, ssl, subprocess, tempfile, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit, parse_qs
from urllib.request import urlopen
from playwright.sync_api import sync_playwright
ROOT=Path(__file__).resolve().parents[1]
CERTCMD=['openssl','req','-x509','-newkey','rsa:2048','-nodes','-days','1',
         '-subj','/CN=localhost','-addext','subjectAltName=IP:127.0.0.1']
KUBE_TOKEN='fixture-kube-ephemeral'
PVE_TOKEN='observability@pve!kennitoring=fixture-pve-ephemeral'
class Api(BaseHTTPRequestHandler):
    def log_message(self,*_): pass
    def do_GET(self):
        path=urlsplit(self.path); q=parse_qs(path.query); token=self.headers.get('Authorization')
        handler={
            '/api/v1/nodes':('Bearer '+self.server.kube_token, self.nodes),
            '/api/v1/namespaces/default/pods':('Bearer '+self.server.kube_token,self.pods),
            '/api2/json/cluster/resources':('PVEAPIToken='+PVE_TOKEN,self.pve),
        }.get(path.path)
        self.server.requests.append((path.path,q))
        if not handler: self.send_error(404);return
        if token!=handler[0] or (self.server.deny_pve and path.path.startswith('/api2')):self.send_error(403);return
        body=json.dumps(handler[1](q)).encode()
        self.send_response(200);self.send_header('Content-Type','application/json');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
    def nodes(self,q):
        assert q.get('limit')==['75']
        self.server.authorization_verified.add(self.server.kube_token)
        if 'continue' not in q:return {'metadata':{'continue':'page/a++='},'items':[{'metadata':{'name':'lab-node-a'},'status':{'conditions':[{'type':'Ready','status':'True'}],'nodeInfo':{'kubeletVersion':'v1.34.1+k3s1'},'allocatable':{'cpu':'4','memory':'7995392Ki'}}}]}
        assert q['continue']==['page/a++=']
        return {'metadata':{},'items':[{'metadata':{'name':'lab-node-b'},'status':{'conditions':[{'type':'Ready','status':'False'}],'nodeInfo':{'kubeletVersion':'v1.34.1+k3s1'},'allocatable':{'cpu':'2','memory':'3891200Ki'}}}]}
    def pods(self,q):
        return {'items':[{'metadata':{'namespace':'default','name':'lab-web'},'spec':{'nodeName':'lab-node-a','containers':[{}]},'status':{'phase':'Running','containerStatuses':[{'ready':True,'restartCount':2}]}}]}
    def pve(self,q):
        assert q['type']==['vm']
        return {'data':[{'type':'qemu','name':'lab-pve<&>','status':'running','node':'lab-pve01','maxcpu':2,'cpu':.025,'mem':631*2**20,'maxmem':2048*2**20}]}
def wait(url):
    for _ in range(100):
        try:
            if urlopen(url+'/healthz',timeout=.5).read()==b'ok':return
        except OSError:time.sleep(.12)
    raise RuntimeError('Rust health unavailable')
def listener_port():
    with socket.socket() as s:s.bind(('127.0.0.1',0));return s.getsockname()[1]
def fixture():
    with tempfile.TemporaryDirectory(prefix='kin-',dir='/tmp') as td:
        tmp=Path(td); cert=tmp/'tls.pem';key=tmp/'key.pem'
        subprocess.run(CERTCMD+['-keyout',str(key),'-out',str(cert)],check=True,capture_output=True)
        for f,token in [('kube',KUBE_TOKEN),('pve',PVE_TOKEN)]:
            file=tmp/f;file.write_text(token+'\n');file.chmod(0o600)
        virsh=tmp/'virsh';virsh.write_text("""#!/bin/sh
set -eu
[ "$1" = --readonly ] && [ "$2" = --connect ] && [ "$4" = domstats ] && [ "$5" = --raw ]
case "$3" in qemu+unix:///session?socket=*/virtqemud-sock-ro) ;; *) exit 9;; esac
printf "Domain: 'lab-local'\\n  state.state=1\\n  vcpu.current=2\\n  balloon.current=1048576\\n"
""");virsh.chmod(0o700)
        api=ThreadingHTTPServer(('127.0.0.1',0),Api); api.deny_pve=False;api.requests=[];api.kube_token=KUBE_TOKEN;api.authorization_verified=set()
        protocol=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER);protocol.load_cert_chain(cert,key);api.socket=protocol.wrap_socket(api.socket,server_side=True)
        threading.Thread(target=api.serve_forever,daemon=True).start()
        https='https://127.0.0.1:'+str(api.server_port);listen='127.0.0.1:'+str(listener_port());url='http://'+listen
        env={k:v for k,v in os.environ.items() if not k.startswith('KENNITORING_')}
        env.update({'PATH':str(tmp)+':'+env.get('PATH',''),'XDG_RUNTIME_DIR':str(tmp),'DOCKER_HOST':'unix:///missing-kennitoring-test.sock',
                    'KENNITORING_BIND':listen,'KENNITORING_K3S_URL':https,'KENNITORING_PVE_URL':https,
                    'KENNITORING_K3S_CA_FILE':str(cert),'KENNITORING_PVE_CA_FILE':str(cert),
                    'KENNITORING_K3S_TOKEN_FILE':str(tmp/'kube'),'KENNITORING_PVE_TOKEN_FILE':str(tmp/'pve')})
        binary=str(ROOT/'target/release/kennitoring')
        proc=subprocess.Popen([binary],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        try:
            wait(url)
            with sync_playwright() as pw:
                browser=pw.chromium.launch(channel='chrome',headless=True)
                page=browser.new_page(viewport={'width':1420,'height':1000})
                page_errors=[]; page.on('pageerror',lambda e:page_errors.append(str(e)))
                page.goto(url)
                for text in ['No local libvirt read-only socket detected.','lab-node-a','lab-node-b','lab-web','lab-pve<&>','1/2 nodes ready']:
                    page.get_by_text(text,exact=not text.endswith('nodes ready')).first.wait_for(timeout=9000)
                assert any(q.get('continue')==['page/a++='] for _,q in api.requests)
                assert 'lab-pve&lt;&amp;&gt;' in page.locator('#infra').inner_html()
                assert KUBE_TOKEN not in page.content() and PVE_TOKEN not in page.content()
                page.set_viewport_size({'width':390,'height':844})
                assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
                (tmp/'libvirt').mkdir()
                with socket.socket(socket.AF_UNIX) as s:
                    s.bind(str(tmp/'libvirt'/'virtqemud-sock-ro'));s.listen()
                    # Refresh is coalesced server-side even when this test polls the HTML often.
                    for _ in range(26):
                        html=urlopen(url+'/fragment/infra').read().decode()
                        if 'lab-local' in html:break
                        time.sleep(1)
                    else:raise AssertionError('rediscovery without restart not observed')
                    page.reload();page.get_by_text('lab-local',exact=True).wait_for(timeout=6000)
                    assert page.get_by_text('Live',exact=True).count()==3
                    page.set_viewport_size({'width':1420,'height':1000})
                    page.evaluate('document.fonts.ready')
                    (ROOT/'artifacts').mkdir(exist_ok=True)
                    page.locator('#infra').screenshot(path=str(ROOT/'artifacts'/'infrastructure-synthetic.png'))
                    api.deny_pve=True
                    rotated='fixture-kube-next'
                    replacement=tmp/'rotated'
                    replacement.write_text(rotated+'\n');replacement.chmod(0o600)
                    replacement.replace(tmp/'kube');api.kube_token=rotated
                    for _ in range(26):
                        html=urlopen(url+'/fragment/infra').read().decode()
                        if rotated in api.authorization_verified and 'Stale' in html:break
                        time.sleep(1)
                    else:raise AssertionError('credential rotation / stale not observed')
                    assert 'lab-local' in html and 'lab-pve&lt;&amp;&gt;' in html and 'API denied read access' in html
                    assert rotated not in html
                    page.reload()
                    assert page.get_by_text('Stale',exact=True).count()==1
                assert not page_errors
                browser.close()
            # A second opt-in instance without the trust root must reject the same TLS peer.
            tls_addr='127.0.0.1:'+str(listener_port()); tls_url='http://'+tls_addr
            reject={**env,'KENNITORING_BIND':tls_addr};reject.pop('KENNITORING_K3S_CA_FILE');reject.pop('KENNITORING_PVE_URL')
            check=subprocess.Popen([binary],env=reject,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            try:
                wait(tls_url)
                for _ in range(20):
                    h=urlopen(tls_url+'/fragment/infra').read().decode()
                    if 'verify its certificate' in h:break
                    time.sleep(.25)
                else:raise AssertionError('untrusted TLS was not rejected')
                assert 'lab-web' not in h
            finally:check.terminate();check.wait(timeout=5)
        finally:
            proc.terminate();proc.wait(timeout=5);api.shutdown();api.server_close()
        print('Infra E2E passed: trusted/untrusted TLS, scopes and pagination, escaping, read-only libvirt invocation, rediscovery, stale cache, mobile layout.')
if __name__=='__main__': fixture()
