#!/usr/bin/env python3
"""gen.py NETHACK/include: writes objects.tsv and monsters.tsv from the pinned NetHack's own headers, a line each in the
game's order, so a line's place is the `otyp` or `mnum` the feed names. `NONE` in a column is no value."""
import os, re, subprocess, sys

inc, here = sys.argv[1], os.path.dirname(os.path.abspath(__file__))
strip = lambda s: re.sub(r"/\*.*?\*/", "", s, flags=re.S)

# Objects: the header's own OBJECTS_ENUM form, saying more of each than its enum name.
src = strip(open(f"{inc}/objects.h").read())
row = "@@ obj $ sym $ wt $ oc1 $ prp $ bits $ sn"
src = re.sub(r"(#elif defined\(OBJECTS_ENUM\)\n)#define OBJ\(name,desc\)\n#define OBJECT\(.*?\)\s*\\\n\s*sn\n",
             lambda m: m[1] + "#define OBJ(name,desc) name ~ desc\n#define OBJECT(obj,bits,prp,sym,prob,dly,wt,cost,sdam,ldam,oc1,oc2,nut,color,sn) " + row + "\n", src, flags=re.S)
text = subprocess.run(["cpp", "-P", "-DOBJECTS_ENUM", "-DMAIL_STRUCTURES", "-"], input=src, capture_output=True, text=True, check=True).stdout
with open(f"{here}/objects.tsv", "w") as f:
    for part in text.split("@@")[1:]:
        obj, sym, wt, ac, prop, bits, sn = [c.strip() for c in part.split("$")]
        name, desc = [(re.findall(r'"([^"]*)"', c) or ["NONE"]) for c in obj.split("~")]
        sn = re.match(r"\w+", sn)[0]
        ac = eval(ac) if sym == "ARMOR_CLASS" else 0
        slot = (re.findall(r"ARM_(\w+)", bits) or ["NONE"])[0]
        f.write("\t".join([sn, sym.removesuffix("_CLASS"), "".join(name), "".join(desc), str(eval(wt)), str(ac), prop, slot]) + "\n")

# Damage kinds that cost more than HP; poison only a hero with no resistance.
COSTLY = set("DRLI STON SLIM DGST SITM SGLD SEDU SSEX WERE ENCH DISN CURS RUST CORR DCAY PLYS SLEE DETH PEST FAMN POLY DRIN SPEL CLRC DRST DRDX DRCO".split())
KEPT = ["M1_FLY", "M1_SWIM", "M1_AMPHIBIOUS", "M1_WALLWALK", "M1_TUNNEL", "M1_POIS", "M1_ACID", "M1_TPORT", "M1_MINDLESS", "M1_NOEYES",
        "M1_NOLIMBS", "M1_NOHANDS", "M1_NOHEAD", "M1_SEE_INVIS", "M2_WERE", "M2_HUMAN", "M2_ELF", "M2_DWARF", "M2_GNOME", "M2_ORC", "M2_UNDEAD", "M2_DEMON", "M2_MINION", "M2_HOSTILE", "M2_PEACEFUL", "M2_COLLECT", "M3_COVETOUS", "M3_WANTSALL", "M2_LORD", "M2_PRINCE",
        "M3_WANTSAMUL", "M3_WAITFORU", "G_NOCORPSE", "MZ_TINY", "MZ_SMALL", "MR_DISINT", "MR_DEATH"]
src = subprocess.run(["cpp", "-P", "-DMON=MON", "-DMAIL_STRUCTURES", f"{inc}/monsters.h"], capture_output=True, text=True, check=True).stdout
with open(f"{here}/monsters.tsv", "w") as f:
    for e in re.split(r"\bMON\(", src):
        names = re.search(r"NAMS?\(([^)]*)\)", e)
        if not names or "LVL(" not in e:
            continue
        *n, align = re.search(r"LVL\(\s*(-?\d+),\s*(-?\d+),\s*(-?\d+),\s*(-?\d+),\s*(\w+|-\d+)", e).groups()
        lvl, speed, ac, mr = map(int, n)
        hit, costs = 0, []
        for at, ad, n, d in re.findall(r"ATTK\(AT_(\w+),\s*AD_(\w+),\s*(\d+),\s*(\d+)\)", e):
            if at in ("NONE", "BOOM"):  # passive, or its own end
                continue
            dmg = int(n) * int(d) + 12 * (at == "WEAP")
            if at == "MAGC" and ad in ("SPEL", "CLRC"):
                dmg = max(dmg, (lvl // 2 + 1) * 6)
            hit += dmg
            costs += [ad] * (ad in COSTLY and ad not in costs)
        flags = [k for k in KEPT if re.search(rf"\b{k}\b", e)]
        pm = re.findall(r"\b([A-Z][A-Z0-9_]+)\s*\)\s*,?\s*$", e.strip())[-1]
        all_names = re.findall(r'"([^"]+)"', names[1])
        f.write("\t".join([pm, re.search(r"\bS_(\w+)", e)[1], "|".join(dict.fromkeys(all_names)), str(lvl), str(speed), str(ac), str(mr), str(hit), ",".join(costs) or "NONE", ",".join(flags) or "NONE", align.replace("A_NONE", "NONE")]) + "\n")
