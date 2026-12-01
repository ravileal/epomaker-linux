#!/usr/bin/env python3
"""Derive re/impl2/unknown-mapping/mapping.json from the vendor bundle.

Method (no guessing):

  keyboard records
    bundle.pretty.js:68991  cD = VendorAProtocolManager
      line 68994  let n = t?.keyMappingConfig?.keyboardProtocol === `v2`
      line 68997  this.keyMappingProtocol = n ? new Cx(...) : new qb(...)
    qb -> protocolId `vendor-a-keymapping-v1` (line 40286)
    Cx -> protocolId `vendor-a-keymapping-v2` (line 44083, extends qb)

    The config class attached to an AD record (`config: new XX`) decides `n`
    by *inheriting* `keyboardProtocol` from its base chain (only LE/RE/KE
    assign `v2`; zE/BE/HE/UE/VE/WE/GE inherit it through RE/UE).

  calibration
    Every record the registry already classifies as YC500 V2 / 容园 v2
    resolves to a config chain that sets v2; every record it classifies as
    容园 v1 resolves to a chain that does not. That agreement is what
    licenses applying the same rule to the unclassified keyboard records.

The registry (crates/epomaker-registry/data/inventory.json) was produced by
re/tools/parse_registry.py with a 4000-char window, so a few rows carry a
productId/configClass stolen from a neighbouring record.  The generator
therefore resolves each row against the real AD record in the bundle and
reports the discrepancy instead of repeating it.

Usage: python3 scripts/gen_mapping.py
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]          # repo root
BUNDLE = ROOT / "re/vendor/bundle.pretty.js"
REGISTRY = ROOT / "crates/epomaker-registry/data/inventory.json"
OUT = Path(__file__).resolve().parents[1] / "mapping.json"

BUNDLE_REL = "re/vendor/bundle.pretty.js"
AD_START, AD_END = 69547, 70012                      # the AD array in the bundle

CLASS_RE = re.compile(
    r"^\s*(?:var\s+)?(\$?[A-Za-z][A-Za-z0-9_]*) = class(?:\s+extends\s+(\$?[A-Za-z][A-Za-z0-9_]*))?\s*\{"
)


def registry_family(vid: int, description: str) -> str:
    """Mirror of crates/epomaker-registry/src/lib.rs::Family::classify."""
    d = description
    if "QMK" in d or "VIA" in d:
        return "qmk"
    if "华奋达" in d:
        return "huafenda"
    if "睿联威" in d:
        return "ruilianwei"
    if "CH585" in d:
        return "ch585"
    if "YC500 V2" in d or "YC500 磁轴 V2" in d:
        return "gen2"
    if "容园 v2" in d or "真 v2" in d:
        return "ch585"
    if "容园 v1" in d or "容园" in d:
        return "yc500"
    if "SDK" in d or "YXT" in d:
        return "oem-sdk"
    if vid == 0x0C45:
        return "sonix"
    return "unknown"


class Bundle:
    def __init__(self, path: Path):
        self.lines = path.read_text(encoding="utf-8").split("\n")
        self.defs: dict[str, tuple[int, str]] = {}
        for i, line in enumerate(self.lines):
            m = CLASS_RE.match(line)
            if m and m.group(1) not in self.defs:
                self.defs[m.group(1)] = (i + 1, m.group(2) or "")

    def chunk(self, name: str) -> str:
        if name not in self.defs:
            return ""
        line_no, _ = self.defs[name]
        out = []
        for j in range(line_no - 1, min(line_no + 60, len(self.lines))):
            if j > line_no - 1 and CLASS_RE.match(self.lines[j]):
                break
            out.append(self.lines[j])
        return "\n".join(out)

    def obj_base(self, name: str) -> tuple[int, str] | None:
        """Some records use `config: kD` where kD is `Object.assign(new NE, {...})`."""
        pat = re.compile(r"^\s*(?:var\s+)?" + re.escape(name) + r" = Object\.assign\(new (\$?[A-Za-z][\w$]*)")
        for i, line in enumerate(self.lines):
            m = pat.match(line)
            if m:
                return i + 1, m.group(1)
        return None

    def chain(self, name: str) -> list[tuple[str, int, str]]:
        out, seen = [], set()
        while name and name not in seen:
            if name in self.defs:
                line_no, base = self.defs[name]
            else:
                ob = self.obj_base(name)
                if not ob:
                    break
                line_no, base = ob
            seen.add(name)
            out.append((name, line_no, base))
            name = base
        return out

    def keyboard_protocol(self, name: str) -> tuple[str, dict | None]:
        """Resolve keyboardProtocol through the base chain."""
        for cls, line_no, _ in self.chain(name):
            body = self.chunk(cls)
            if "keyboardProtocol = `v2`" in body:
                return "v2", {"class": cls, "file": BUNDLE_REL, "line": line_no}
            if "keyboardProtocol = `v1`" in body:
                return "v1", {"class": cls, "file": BUNDLE_REL, "line": line_no}
        return "v1", None  # absent -> cD's `=== 'v2'` test falls through

    def ad_records(self) -> list[dict]:
        """The 30 base AD records (wirelessForm clones are not repeated here)."""
        starts = [i for i in range(AD_START - 1, AD_END)
                  if re.match(r"^ vendorId: \d+,", self.lines[i])]
        out = []
        for k, i in enumerate(starts):
            end = starts[k + 1] if k + 1 < len(starts) else AD_END
            rec = {"line": i + 1, "vendorId": int(self.lines[i].split(",")[0].split(":")[1])}
            for j in range(i, end):
                s = self.lines[j].strip()
                if s.startswith("productId:") and "productId" not in rec:
                    rec["productId"] = int(s.split(":")[1].strip(","))
                elif s.startswith("name:"):
                    rec["name"] = s[len("name: "):].strip("`,")
                elif s.startswith("config:"):
                    rest = s[len("config: "):]
                    m = re.match(r"(?:new )?(\$?[A-Za-z][\w$]*)", rest)
                    rec["config"] = m.group(1) if m else None
                    rec["configLine"] = j + 1
                elif s.startswith("wirelessForm:"):
                    rec["wirelessLine"] = j + 1
                    for t in range(j, min(j + 4, end)):
                        if self.lines[t].strip().startswith("productId:"):
                            rec["wirelessPid"] = int(self.lines[t].split(":")[1].strip(","))
            out.append(rec)
        return out


QB = {"class": "qb", "file": BUNDLE_REL, "line": 40286}
CX = {"class": "Cx", "file": BUNDLE_REL, "line": 44083}
INSTANTIATED_AT = {"file": BUNDLE_REL, "line": 68997}

# Records whose protocol module is chosen by another factory: curated with the
# exact lines that prove it.  Keyed by (vendorId, productId) as the registry has it.
NON_KEYBOARD = {
    (0x3151, 0x5052): dict(
        kind="receiver-clone",
        bundle_record_line=70007,
        config_class="kE",
        base_chain=[{"class": "kE", "extends": "DE", "line": 68168},
                    {"class": "DE", "extends": None, "line": 68070}],
        protocol_module=QB,
        instantiated_at=68997,
        protocol_id="vendor-a-keymapping-v1",
        variant="vendor-a-keymapping-v1 (qb)",
        family="yc500",
        confidence="high",
        reason=(
            "Registro sem nome/descrição: é o clone de receptor que OD/DD geram a partir "
            "do wirelessForm do TH80 V2 (DD :69508, OD :69526, wirelessForm productId 20562 "
            "em :70007). O clone herda config kE e é registrado com cD em :70018, logo "
            "keyboardProtocol v1 -> qb -> 'vendor-a-keymapping-v1'."
        ),
    ),
    (0x3151, 0x5048): dict(
        kind="hit-controller",
        bundle_record_line=72112,
        config_class="QO",
        base_chain=[{"class": "QO", "extends": "DE", "line": 71956},
                    {"class": "DE", "extends": None, "line": 68070}],
        protocol_module={"class": "KO", "file": BUNDLE_REL, "line": 71318},
        instantiated_at=72146,
        protocol_id="vendor-a-hit",
        variant="vendor-a-hit (KO)",
        family="yc500",
        confidence="medium",
        reason=(
            "Registro sem nome: é o HIT (MD productId 20552 em :70031; registro real $O "
            "'3151-5048-HIT-3917' em :72112, registrado por tk() em :72215 com o manager "
            "ek :72124). QO extends DE (:71956) e não atribui keyboardProtocol; o "
            "transporte de identidade é o mesmo quadro v1 de 64 bytes com header 0x8F "
            "(:70034 ND/PD), por isso família yc500 — mas a camada de comandos é própria "
            "(KO :71318, protocolId 'vendor-a-hit'), não qb."
        ),
    ),
    (0x3151, 0x504a): dict(
        kind="hit-screen-interface",
        bundle_record_line=70062,
        config_class=None,
        base_chain=[{"class": "BD", "extends": "sa", "line": 70066}],
        protocol_module={"class": "BD", "file": BUNDLE_REL, "line": 70066},
        instantiated_at=70066,
        protocol_id="vendor-a-hit (screen transport)",
        variant="vendor-a-hit screen transport (BD/zO)",
        family="yc500",
        confidence="medium",
        reason=(
            "Registro sem nome/descrição: é o descritor da interface de tela do HIT "
            "(zD {12625, 20554, usagePage 0xFF01, usage 1} em :70062; BD :70066 exige "
            "identidade de produto 3918 em :70079). Não é uma linha de modelo — acompanha "
            "o HIT (família yc500) usando o transporte de tela próprio BD/zO (:70657)."
        ),
    ),
    (0x3151, 0x503a): dict(
        kind="mouse",
        bundle_record_line=76484,
        config_class="Wk",
        base_chain=[{"class": "Wk", "extends": "Pk", "line": 73723},
                    {"class": "Pk", "extends": None, "line": 73536}],
        protocol_module={"class": "qA", "file": BUNDLE_REL, "line": 76426},
        instantiated_at=76671,
        protocol_id="vendor-a-mouse-device-v2-real",
        variant="vendor-a-mouse-device-v2-real (qA -> KA -> EA)",
        family="ch585",
        confidence="high",
        reason=(
            "EM5 PRO usa config Wk (:73723), que herda de Pk o mouseConfig.protocolGen "
            "`ch585-v2` (:73620). YA.registerAll (:76666) roteia Wk para qA (:76426) e HA "
            "(:76002) entra no ramo v2-real quando protocolGen é ch585-v2 (:76005), "
            "instanciando EA/KA com protocolId 'vendor-a-mouse-device-v2-real' (:74991)."
        ),
    ),
    (0x3151, 0x402a): dict(
        kind="mouse",
        bundle_record_line=76590,
        config_class="Ek",
        base_chain=[{"class": "Ek", "extends": None, "line": 73017}],
        protocol_module={"class": "HA", "file": BUNDLE_REL, "line": 76002},
        instantiated_at=76671,
        protocol_id="vendor-a-mouse-device-v2",
        variant="vendor-a-mouse-device-v2 (HA/Xk)",
        family="yc500",
        confidence="high",
        reason=(
            "Click 8K usa config Ek (:73017) com mouseConfig.protocolGen `rongyuan-v1` "
            "(:73107). YA (:76666) roteia config não-Wk para HA e HA cai no ramo '容园 v1 "
            "协议 (FEA_CMD_* / Click Lite / Click Plus)' (:76012), instanciando Xk com "
            "protocolId 'vendor-a-mouse-device-v2' (:73845)."
        ),
    ),
    (0x3554, 0xf515): dict(
        kind="mouse",
        bundle_record_line=80060,
        config_class="kj",
        base_chain=[{"class": "kj", "extends": None, "line": 77353}],
        protocol_module={"class": "kM", "file": BUNDLE_REL, "line": 79774},
        instantiated_at=80091,
        protocol_id="nex-device-v1",
        variant="nex-device-v1 (kM -> Gj)",
        family="oem-sdk",
        confidence="high",
        reason=(
            "Nex Pro é registrado por jM (:80087) com o manager kM (:79774) e transporte "
            "cj (:76734); kM instancia Gj (protocolId 'nex-device-v1', :78536) sobre o "
            "flash codec — pilha SDK do fabricante, sem RE de protocolo (família oem-sdk)."
        ),
    ),
}

TWIN = {(0x3151, 0x5040): (0x3151, 0x503a),
        (0x3151, 0x402d): (0x3151, 0x402a),
        (0x3554, 0xf517): (0x3554, 0xf515)}


def is_receiver_pid(ad: list[dict], rec: dict) -> bool:
    """True when the row's productId is another record's wirelessForm pid."""
    pid = rec.get("productId")
    if not pid:
        return False
    for r in ad:
        if r.get("wirelessPid") == pid and r.get("name") != rec.get("name"):
            return True
    return False


def match_ad(ad: list[dict], rec: dict) -> dict | None:
    name = rec.get("name")
    if not name:
        return None
    cand = [r for r in ad if r.get("name") == name]
    if not cand:
        return None
    pid = rec["productId"]
    exact = [r for r in cand if r.get("productId") == pid]
    if exact:
        return exact[0]
    # registry row lost its productId to a neighbouring record: prefer the
    # candidate whose config class the registry also recorded.
    cc = rec.get("configClass")
    same_cfg = [r for r in cand if cc and r.get("config") == cc]
    return (same_cfg or cand)[0]


def main() -> int:
    b = Bundle(BUNDLE)
    registry = json.loads(REGISTRY.read_text(encoding="utf-8"))
    ad = b.ad_records()
    if len(registry) != 71:
        print(f"registry changed: {len(registry)} records", file=sys.stderr)
        return 1

    unknown_idx = [i for i, r in enumerate(registry)
                   if registry_family(r["vendorId"], r.get("description") or "") == "unknown"]

    calibration = {"gen2_agree": 0, "gen2_total": 0, "yc500_agree": 0, "yc500_total": 0,
                   "models": [], "excludedParserArtifacts": [], "disagreements": []}
    seen_models = set()
    for ridx, r in enumerate(registry):
        fam = registry_family(r["vendorId"], r.get("description") or "")
        if fam not in ("gen2", "yc500"):
            continue
        exact = [a for a in ad if a.get("name") == r.get("name")
                 and a.get("productId") == r.get("productId")]
        if not exact:
            calibration["excludedParserArtifacts"].append({
                "registryIndex": ridx,
                "name": r.get("name"),
                "productId": r.get("productId"),
                "reason": "nenhum registro AD com este par nome+productId; o productId desta "
                          "linha é o wirelessForm (receptor 2.4G) de outro registro, então a "
                          "descrição de família foi herdada do vizinho na janela do parser",
            })
            continue
        cc = exact[0]["config"]
        if not cc or not b.chain(cc):
            calibration["disagreements"].append({"name": r.get("name"), "reason": "no config class"})
            continue
        kp, setter = b.keyboard_protocol(cc)
        ok = (kp == "v2") if fam == "gen2" else (kp == "v1")
        key = (r.get("name"), fam)
        if key in seen_models:
            continue
        seen_models.add(key)
        calibration[f"{fam}_total"] += 1
        calibration[f"{fam}_agree"] += ok
        calibration["models"].append({
            "name": r.get("name"), "configClass": cc, "keyboardProtocol": kp,
            "familyByDescription": fam, "agree": ok,
            "keyboardProtocolSetBy": setter, "configLine": exact[0]["configLine"],
        })
        if not ok:
            calibration["disagreements"].append({"name": r.get("name"), "configClass": cc,
                                                 "family": fam, "keyboardProtocol": kp})

    records = []
    for idx in unknown_idx:
        r = registry[idx]
        vid, pid = r["vendorId"], r["productId"]
        key = (vid, pid)

        if key in NON_KEYBOARD or key in TWIN:
            src_key = TWIN.get(key, key)
            nb = NON_KEYBOARD[src_key]
            reason = nb["reason"] + (" Este é o gêmeo 2.4G do mesmo modelo." if key in TWIN else "")
            records.append({
                "registryIndex": idx,
                "vendorId": vid,
                "productId": pid,
                "name": r.get("name"),
                "description": r.get("description"),
                "configClass": r.get("configClass"),
                "resolution": {
                    "path": nb["kind"],
                    "bundleRecord": {"file": BUNDLE_REL, "line": nb["bundle_record_line"]},
                    "configClassInBundle": nb["config_class"],
                    "baseChain": nb["base_chain"],
                    "protocolModule": nb["protocol_module"],
                    "instantiatedAt": {"file": BUNDLE_REL, "line": nb["instantiated_at"]},
                    "protocolId": nb["protocol_id"],
                    "family": nb["family"],
                    "variant": nb["variant"],
                    "confidence": nb["confidence"],
                    "reason": reason,
                },
            })
            continue

        hit = match_ad(ad, r)
        if not hit or not hit.get("config") or not b.chain(hit["config"]):
            print(f"cannot resolve config class for record {idx}", file=sys.stderr)
            return 1
        cc = hit["config"]
        kp, setter = b.keyboard_protocol(cc)
        chain = [{"class": c, "extends": ext or None, "line": ln} for c, ln, ext in b.chain(cc)]
        module, proto = (CX, "vendor-a-keymapping-v2") if kp == "v2" else (QB, "vendor-a-keymapping-v1")
        notes = []
        if r.get("configClass") != cc:
            notes.append(
                f"o registry traz configClass {r.get('configClass')}, mas o registro real em "
                f"{BUNDLE_REL}:{hit['line']} usa {cc} (: {hit['configLine']}); a família não muda "
                "porque as duas classes derivam de NE sem keyboardProtocol"
                if r.get("configClass") not in (None, cc) and
                   b.keyboard_protocol(r.get("configClass", cc))[0] == kp
                else f"o registry traz configClass {r.get('configClass')}, o bundle usa {cc}"
            )
        if hit.get("productId") != pid:
            notes.append(f"productId do registry (0x{pid:04x}) veio da janela do parser; "
                         f"o registro real é 0x{hit['productId']:04x} (: {hit['line']})")
        if is_receiver_pid(ad, r):
            notes.append(f"0x{pid:04x} é o productId de wirelessForm (receptor 2.4G) de outro "
                         "registro; esta linha é um clone/artefato do parser, não um modelo novo")
        records.append({
            "registryIndex": idx,
            "vendorId": vid,
            "productId": pid,
            "name": r.get("name"),
            "description": r.get("description"),
            "configClass": r.get("configClass"),
            "resolution": {
                "path": "vendor-a-keyboard",
                "bundleRecord": {"file": BUNDLE_REL, "line": hit["line"]},
                "bundleProductId": hit.get("productId"),
                "configClassInBundle": cc,
                "configClassLine": hit["configLine"],
                "baseChain": chain,
                "keyboardProtocol": kp,
                "keyboardProtocolSetBy": setter,
                "protocolModule": module,
                "instantiatedAt": INSTANTIATED_AT,
                "protocolId": proto,
                "family": "gen2" if kp == "v2" else "yc500",
                "variant": f"{proto} ({module['class']})",
                "confidence": "high" if not notes else "medium",
                "reason": (
                    f"config {cc} em :{hit['configLine']} -> cadeia "
                    f"{' -> '.join(c['class'] for c in chain)}; "
                    + (f"keyboardProtocol `v2` atribuído em {setter['class']} (:{setter['line']})"
                       if setter else
                       "nenhuma classe da cadeia atribui keyboardProtocol, então cD (:68994) "
                       "cai no ramo v1")
                    + f" -> cD instancia {module['class']} (:68997) com protocolId `{proto}`."
                ),
                "notes": notes,
            },
        })

    out = {
        "generatedFrom": BUNDLE_REL,
        "registry": "crates/epomaker-registry/data/inventory.json",
        "registryRecords": len(registry),
        "recordsTotalUnknown": len(unknown_idx),
        "factory": {
            "manager": {"class": "cD", "line": 68991, "role": "VendorAProtocolManager"},
            "dispatchKey": "keyMappingConfig.keyboardProtocol === 'v2' (linha 68994)",
            "instantiationLine": 68997,
            "registration": {"class": "jD", "line": 70014, "callLine": 70018,
                             "call": "registerDevice(t.vendorId, t.productId, cD, t, ED)"},
            "variants": {
                "v1": {"class": "qb", "line": 40286, "protocolId": "vendor-a-keymapping-v1"},
                "v2": {"class": "Cx", "line": 44083, "protocolId": "vendor-a-keymapping-v2"},
            },
        },
        "calibration": calibration,
        "records": records,
    }
    OUT.write_text(json.dumps(out, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"wrote {OUT}: {len(records)} records; calibration={calibration}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
