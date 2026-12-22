import json,sys
d=json.load(open(sys.argv[1],encoding="utf-8"))
for k,v in sorted(d.items()):
    r=v.get("result") or {}; q=r.get("mesh_check") or {}
    print(k,"OK" if v["ok"] else "FAIL",v.get("ms"),"ms, preview",v.get("pms"),"ms %.1fe9"%((v.get("pfuel") or 0)/1e9),"calls",v.get("calls"),"fuel %.1fe9"%((v.get("fuel") or 0)/1e9),"clean",q.get("clean"),"edge",q.get("edge_length_mm"),"wall",q.get("thinnest_wall_mm"),[b for b in v.get("bodies",[])][:3])
    if v["ok"]: print("   ",r.get("note"),"|",r.get("warning"))
    else: print("   ",v["err"][:700])
