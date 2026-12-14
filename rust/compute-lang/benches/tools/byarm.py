"""Attributes callgrind instruction counts to the interpreter's opcode handlers.

Usage: byarm.py callgrind.out objdump.txt src/vm/interp/mod.rs divisor

objdump.txt must come from `objdump -d -l --inlines`. Each executed machine instruction
is charged to the outermost line of the source file (the fast tier's) in its inline chain,
and that line to the enclosing `ins::OPCODE =>` match arm, `macro_rules!` macro (macro
code is attributed to the macro's definition) or function. So a helper inlined into an
arm counts as the arm. Instructions outside the file's inline chains are reported by
symbol as "other: ...". Totals are divided by `divisor`.
"""
import re,sys,collections
cg,dis,src,div=sys.argv[1],sys.argv[2],sys.argv[3],float(sys.argv[4])
c={};skip=False;cur=0
for line in open(cg):
    if line.startswith("calls="): skip=True; continue
    m=re.match(r'^(0x[0-9a-f]+|[+-]\d+|\*)\s+\S+\s+(\d+)',line)
    if m:
        t=m.group(1)
        if t.startswith("0x"): cur=int(t,16)
        elif t!="*": cur+=int(t)
        if skip: skip=False; continue
        c[cur]=c.get(cur,0)+int(m.group(2))
# The source file as debug info names it, from `src/` on.
src_name=re.escape(src[src.rindex("src/"):])
# arm ranges in the source file
arms=[]
lines=open(src).read().split("\n")
for i,l in enumerate(lines,1):
    m=re.match(r'\s+(ins::\w+)( \| ins::\w+)* =>',l)
    if m: arms.append((i,m.group(1)))
    m=re.match(r'\s+macro_rules! (\w+)',l)
    if m: arms.append((i,m.group(1)+"!"))
    m=re.match(r'\s+let w = loop \{',l)
    if m: arms.append((i,"dispatch"))
    m=re.match(r'\s+(?:pub\(crate\) )?fn (\w+)',l)
    if m: arms.append((i,"fn "+m.group(1)))
arms.sort()
import bisect
starts=[a for a,_ in arms]
def arm_of(line):
    k=bisect.bisect_right(starts,line)-1
    return arms[k][1] if k>=0 else "?"
# Each instruction is attributed to the outermost source-file line of its inline chain.
agg=collections.Counter(); pending=[]; last=None; fn=""
for l in open(dis):
    if l.endswith(">:\n"):
        fn=l.strip(); last=None; pending=[]; continue
    m=re.match(r'^\s+([0-9a-f]+):',l)
    if m:
        hits=[int(x) for x in re.findall(src_name+r':(\d+)', "".join(pending))]
        if hits: last=hits[-1]
        elif pending and not any(re.search(src_name, q) for q in pending) and any(q.startswith("/") for q in pending): last=None
        pending=[]
        a=int(m.group(1),16); n=c.get(a,0)
        if n:
            agg[arm_of(last) if last else "other: "+fn[-50:]]+=n
        continue
    pending.append(l)
tot=sum(agg.values())
print(f"total {tot/div:.0f} per unit")
for k,v in agg.most_common(30): print(f"{v/div:9.1f} {k}")
