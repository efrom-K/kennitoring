"""Measure server RSS & CPU time, one visible Chrome tab. No Docker / no remote hosts."""
import argparse, json, os, re, statistics, subprocess, sys, tempfile, time
from pathlib import Path
from urllib.request import urlopen
from playwright.sync_api import sync_playwright
ROOT=Path(__file__).resolve().parents[1]
def sample(pid):
    fields=subprocess.check_output(['ps','-o','rss=,time=','-p',str(pid)],text=True).split()
    sec=0.
    for field in fields[1].split(':'):sec=60*sec+float(field)
    return int(fields[0])/1024,sec
def bench(b,kind,args,tmp):
    import socket
    with socket.socket() as sock:sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
    addr='127.0.0.1:'+str(port);url='http://'+addr
    env={**os.environ,'KENNITORING_BIND':addr,'DOCKER_HOST':'unix://'+str(tmp/'missing.sock'),'STREAMLIT_BROWSER_GATHER_USAGE_STATS':'false','PYTHONDONTWRITEBYTECODE':'1'}
    if kind=='rust':cmd=[str(ROOT/'target/release/kennitoring')];health='/healthz';cwd=ROOT
    else:
        cmd=[str(args.venv/'bin/python'),'-m','streamlit','run',str(args.legacy/'app.py'),'--server.headless=true','--server.address=127.0.0.1','--server.port='+str(port)];health='/_stcore/health';cwd=args.legacy
        if kind=='python-compatible':
            shim=tmp/'compat';shim.mkdir(exist_ok=True);(shim/'sitecustomize.py').write_text('import psutil\nif not hasattr(psutil, "sensors_temperatures"): psutil.sensors_temperatures=lambda:{}\n')
            env['PYTHONPATH']=str(shim)
    with (tmp/(kind+'.log')).open('wb') as log:
        proc=subprocess.Popen(cmd,cwd=cwd,env=env,stdout=log,stderr=log);page=b.new_page(viewport={'width':1400,'height':920})
        try:
            for _ in range(120):
                try:
                    with urlopen(url+health,timeout=.5) as r:
                        if r.status==200:break
                except OSError:time.sleep(.12)
            else:raise RuntimeError('No listener')
            page.route(re.compile(r'^https?://(?!127\.0\.0\.1:)'),lambda r:r.abort())
            page.goto(url);page.get_by_text('KENNITORING NODE',exact=True).first.wait_for(timeout=45000)
            if kind=='python-original':
                err=page.get_by_text("module 'psutil' has no attribute 'sensors_temperatures'",exact=False).first
                try:err.wait_for(timeout=11000);return {'baseline':'system panel errors: psutil.sensors_temperatures absent'}
                except Exception:
                    if page.get_by_text('SYSTEM RESOURCES',exact=True).count():return {'baseline':'system panel works'}
                    return {'baseline':'no verified system panel; not compared'}
            page.get_by_text('SYSTEM RESOURCES',exact=True).first.wait_for(timeout=30000)
            page.wait_for_timeout(2500);_,start_cpu=sample(proc.pid);t0=time.monotonic();rss=[]
            for _ in range(args.seconds):time.sleep(1);r,c=sample(proc.pid);rss.append(r)
            dt=time.monotonic()-t0;total=c-start_cpu
            return dict(median_rss_MiB=round(statistics.median(rss),2),max_rss_MiB=round(max(rss),2),duration_s=round(dt,2),server_cpu_s=round(total,3),percent_of_one_cpu=round(100*total/dt,2),samples=len(rss))
        finally:
            page.close();proc.terminate()
            try:proc.wait(timeout=6)
            except subprocess.TimeoutExpired:proc.kill();proc.wait()
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--legacy',type=Path,required=True);p.add_argument('--venv',type=Path,required=True);p.add_argument('--seconds',type=int,default=30);a=p.parse_args();a.venv=a.venv.resolve();a.legacy=a.legacy.resolve()
    with tempfile.TemporaryDirectory(prefix='kennitoring-bench-') as td,sync_playwright() as pw:
        browser=pw.chromium.launch(channel='chrome',headless=True);result={}
        for name in ['python-original','python-compatible','rust']:
            result[name]=bench(browser,name,a,Path(td));print(name,result[name],flush=True)
        browser.close();(ROOT/'artifacts'/'benchmark.json').write_text(json.dumps(result,indent=2)+'\n')
