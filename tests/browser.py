"""Exercise the actual release binary in Chrome, no production Docker/hosts involved."""
import os, re, json, socket, socketserver, subprocess, tempfile, threading, time, sys
from pathlib import Path
from http.server import BaseHTTPRequestHandler
from urllib.request import urlopen, Request
from urllib.error import HTTPError, URLError
from playwright.sync_api import sync_playwright
ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/'artifacts'
def port():
    with socket.socket() as s:
        s.bind(('127.0.0.1',0))
        return s.getsockname()[1]
def wait(url):
    for _ in range(120):
        try:
            with urlopen(url+'/healthz',timeout=.5) as r:
                if r.read()==b'ok': return
        except (URLError,OSError): time.sleep(.1)
    raise RuntimeError('server did not start')
class Mock(socketserver.ThreadingMixIn,socketserver.UnixStreamServer): daemon_threads=True
class Engine(BaseHTTPRequestHandler):
    def log_message(self,*a): pass
    def do_GET(self):
        srv=self.server
        with srv.lock: srv.paths.append(self.path)
        if self.path=='/version': self.send_json({'ApiVersion':'1.44'});return
        if self.path=='/v1.44/containers/json':
            self.send_json([{'Id':format(i,'064x'),'Names':['/node-'+str(i)],'Ports':[{'PublicPort':8000+i}],'State':'running'} for i in range(1,7)]);return
        match=re.fullmatch(r'/v1\.44/containers/([0-9a-f]{64})/stats\?stream=false',self.path)
        if match:
            with srv.lock: srv.active+=1;srv.peak=max(srv.peak,srv.active)
            try:
                i=int(match[1],16);time.sleep(.12)
                self.send_json({'cpu_stats':{'online_cpus':2,'cpu_usage':{'total_usage':100+i},'system_cpu_usage':150},'precpu_stats':{'cpu_usage':{'total_usage':100},'system_cpu_usage':100},'memory_stats':{'usage':i*2**20,'stats':{'inactive_file':0}}})
            finally:
                with srv.lock:srv.active-=1
            return
        self.send_error(404)
    def send_json(self,d):
        b=json.dumps(d).encode();self.send_response(200);self.send_header('Content-Length',str(len(b)));self.end_headers();self.wfile.write(b)
def run():
    OUT.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir='/tmp',prefix='kenqa-') as tmp:
        path=tmp+'/engine.sock';m=Mock(path,Engine);m.lock=threading.Lock();m.active=0;m.peak=0;m.paths=[]
        threading.Thread(target=m.serve_forever,daemon=True).start()
        p=port();url=f'http://127.0.0.1:{p}';proc=subprocess.Popen([str(ROOT/'target/release/kennitoring')],env={**os.environ,'KENNITORING_BIND':f'127.0.0.1:{p}','DOCKER_HOST':'unix://'+path},stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        try:
            wait(url)
            for path_,method,code in [('/unknown','GET',404),('/fragment/system','POST',405)]:
                try:urlopen(Request(url+path_,method=method));raise AssertionError(method)
                except HTTPError as e:assert e.code==code
            with sync_playwright() as pw:
                browser=pw.chromium.launch(channel='chrome',headless=True)
                page=browser.new_page(viewport={'width':1400,'height':920},device_scale_factor=1)
                errors=[]; requests=[];page.on('pageerror',lambda e: errors.append(str(e)))
                page.on('request',lambda r: requests.append(r.url));page.goto(url)
                for heading in ['KENNITORING NODE','SYSTEM RESOURCES','NETWORK I/O','STORAGE']:assert page.get_by_role('heading',name=heading,exact=True).count()==1
                page.get_by_role('heading',name='CONTAINERS (6)').wait_for(timeout=12500)
                page.evaluate('document.fonts.ready');assert page.evaluate("document.fonts.check('16px \"JetBrains Mono\"')")
                assert page.get_by_text('8003',exact=True).is_visible()
                assert page.locator('#docker-table tbody tr').count()==6 and m.peak==4
                page.get_by_role('button',name='CPU',exact=True).dblclick();assert page.locator('#docker-table tbody tr').first.locator('td').nth(1).inner_text()=='node-6'
                assert page.locator('#docker-table tbody tr').first.locator('td').nth(3).inner_text()=='24.0%'
                search=page.get_by_role('searchbox',name='Search containers');search.fill('node-4')
                assert page.locator('#docker-table tbody tr:visible').count()==1
                with page.expect_download() as downloaded: page.locator('#containers .tools [data-action=csv]').click()
                assert downloaded.value.suggested_filename=='kennitoring-docker-table.csv'
                assert 'node-4' in Path(downloaded.value.path()).read_text()
                search.fill('');page.locator('#containers [data-action=expand]').click()
                assert page.locator("body").get_attribute("data-expanded")=="docker-table"
                assert page.locator("#containers").bounding_box()["width"] == 1400
                page.keyboard.press('Escape');assert not page.locator('body').get_attribute('data-expanded')
                page.get_by_text('Settings',exact=True).click();page.locator('#live').uncheck();page.wait_for_timeout(300)
                num=len(requests);page.wait_for_timeout(1300);assert len(requests)==num,'paused page made a request'
                page.locator('#live').check();page.wait_for_timeout(1500);assert any('/fragment/system' in r for r in requests[num:])
                page.get_by_text('Settings',exact=True).click()
                before=page.locator('body *').count();page.wait_for_timeout(2200);assert abs(page.locator('body *').count()-before)<5
                page.screenshot(path=str(OUT/'desktop.png'),full_page=True)
                page.set_viewport_size({'width':390,'height':844});page.wait_for_timeout(100)
                assert page.evaluate('document.documentElement.scrollWidth <= innerWidth');page.screenshot(path=str(OUT/'mobile.png'),full_page=True)
                assert all(r.startswith(url) for r in requests);assert not errors,errors
                m.shutdown();m.server_close()
                page.get_by_text('Docker unavailable · showing last sample').wait_for(timeout=16000)
                assert page.locator('#docker-table tbody tr').count()==6
                browser.close();print(f'Browser passed desktop/mobile, font offline, pause/resume, sorting, 6 rows, stale Docker, max {m.peak} concurrent GETs. Captures: artifacts/')
        finally:
            proc.terminate();proc.wait(timeout=5);m.server_close()
if __name__=='__main__':run()
