"""Independent verifier for SPEC.md, written from the spec alone (stdlib only).

usage: python3 -I tools/spec_verify.py LOG_FILE TICK:HASH
It must accept tests/vectors/chain-v3.log against the head given in SPEC.md.
It assumes a well-formed log; the Rust verifier is the one with error reporting.
"""
import hashlib, struct, sys, math
def u64(v): return struct.pack('<Q', v)
def f64(v): return struct.pack('<d', v)
def bits(v): return struct.unpack('<Q', struct.pack('<d', v))[0]
text = open(sys.argv[1]).read().splitlines()
T, A = sys.argv[2].split(':'); T = int(T)
lines = [l for l in text if l.strip() and not l.startswith('#')]
cfg = dict(kv.split('=',1) for kv in lines[0].split(' '))
assert cfg['config'] == '3', 'not a format 3 log'
caps = [float(x) for x in cfg['caps'].split(',')]; floors = [float(x) for x in cfg['floors'].split(',')]
db = float(cfg['deadband']); n = len(caps)
G = hashlib.sha256(b"constraint-governor/v3/genesis\0" + u64(n) + b''.join(map(f64,caps)) + b''.join(map(f64,floors)) + f64(db)).hexdigest()
print("genesis", G)
tick, prev = 0, G; alloc = list(floors); nr = nR = 0
def target(r, d):
    f = d if d > floors[r] else floors[r]
    return caps[r] if f > caps[r] else f
for i, l in enumerate(lines[1:]):
    c = dict(kv.split('=',1) for kv in l.split(' '))
    d = [float(x) for x in c['d'].split(',')]; a = [float(x) for x in c['a'].split(',')]
    rf = [ch == '1' for ch in c['r']]
    msg = (b"constraint-governor/v3/record\0" + bytes.fromhex(c['prev']) + u64(int(c['t'])) + u64(len(d)) + u64(len(a)) + u64(len(rf))
           + b''.join(map(f64,d)) + b''.join(map(f64,a)) + bytes(int(x) for x in rf) + bytes([int(c['R'])]) + u64(int(c['nr'])) + u64(int(c['nR'])))
    h = hashlib.sha256(msg).hexdigest()
    assert h == c['h'].lower(), (i, 'hash')
    assert int(c['t']) == tick + 1 and c['prev'].lower() == prev, (i, 'link')
    re = any(abs(target(r, d[r]) - alloc[r]) > db * caps[r] for r in range(n))
    if re: alloc = [target(r, d[r]) for r in range(n)]
    nr += sum(1 for r in range(n) if d[r] > caps[r]); nR += int(re)
    assert [bits(x) for x in alloc] == [bits(x) for x in a] and rf == [d[r] > caps[r] for r in range(n)] and int(re) == int(c['R']) and nr == int(c['nr']) and nR == int(c['nR']), (i, 'replay')
    tick, prev = int(c['t']), h
assert (tick, prev) == (T, A.lower()), 'anchor'
print("OK", tick, "records")
