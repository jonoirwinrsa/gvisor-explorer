import json, os, socket, ssl, sqlite3, ctypes, threading, subprocess
libc = ctypes.CDLL(None, use_errno=True)
for name, nr in (("io_uring_setup", 425), ("perf_event_open", 241), ("bpf", 280), ("userfaultfd", 282), ("kcmp", 272), ("process_madvise", 440), ("fanotify_init", 262), ("pidfd_open", 434), ("memfd_secret", 447), ("bogus", 9999)):
    r = libc.syscall(nr, 0, 0, 0, 0, 0)
    print(name, r, os.strerror(ctypes.get_errno()))
try: open('/nonexistent/file')
except OSError as e: print(e)
print(len(open('/proc/self/mountinfo').read()))
def w(n):
    s = 0
    for i in range(20000): s += i
    open('/tmp/t%d' % n, 'w').write(str(s))
    os.stat('/etc/hostname')
ts = [threading.Thread(target=w, args=(i,)) for i in range(4)]
[t.start() for t in ts]; [t.join() for t in ts]
print(subprocess.run(['ls', '/usr'], capture_output=True).stdout.decode().split())
s = socket.socket(); print(s.connect_ex(('127.0.0.1', 9))); s.close()
c = sqlite3.connect(':memory:'); c.execute('create table t(a)')
ssl.create_default_context()
print(len(os.listdir('/usr')), json.dumps({"ok": 1}))
