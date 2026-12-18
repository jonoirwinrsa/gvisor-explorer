import http.server
import json
import os
import sqlite3
import ssl
import threading
import time
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
exec(compile(open(os.path.join(HERE, "probe.py")).read(), "probe.py", "exec"))


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = json.dumps({"path": self.path, "t": time.time()}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
port = srv.server_address[1]
threading.Thread(target=srv.serve_forever, daemon=True).start()

ssl.create_default_context()
db = sqlite3.connect("/tmp/realistic.db")
db.execute("create table if not exists kv(k text primary key, v text)")

end = time.time() + float(os.environ.get("GX_DURATION", "25"))
n = 0
while time.time() < end:
    with urllib.request.urlopen("http://127.0.0.1:%d/item/%d" % (port, n)) as r:
        doc = json.loads(r.read())
    db.execute("insert or replace into kv values(?, ?)", (str(n % 200), json.dumps(doc)))
    if n % 20 == 0:
        db.commit()
        with open("/tmp/realistic.out", "w") as f:
            f.write(json.dumps(doc))
        os.stat("/tmp/realistic.out")
    n += 1
db.commit()
print("requests", n, "rows", db.execute("select count(*) from kv").fetchone()[0])
srv.shutdown()
