import time
t0 = time.time()
p0 = time.perf_counter()
import json
import http.server
import email
import xml.dom.minidom
import sqlite3
import decimal
import asyncio
import unittest
import argparse
import csv
import http.client

table = {i: str(i) * 8 for i in range(3_000_000)}

print(json.dumps({"start_wall": t0, "setup_ms": round((time.perf_counter() - p0) * 1000, 1)}), flush=True)


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = b"ok %d" % len(table)
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


http.server.HTTPServer(("127.0.0.1", 8080), Handler).serve_forever()
