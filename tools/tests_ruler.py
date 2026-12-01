#!/usr/bin/env python3
"""Tests for tools/ruler.py — stdlib only, no pytest.

Run: python3 tools/tests_ruler.py
"""

import contextlib
import io
import json
import os
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import ruler  # noqa: E402

ALL_FAMILIES = [family["name"] for family in ruler.FAMILIES]


def device(description, vendor_id=0x3151, product_id=0x5038, name="Fake Board"):
    return {
        "vendorId": vendor_id,
        "productId": product_id,
        "name": name,
        "description": description,
        "configClass": "PE",
        "productNum": 1000,
    }


def proof(kind="physical", family="qmk-via"):
    """A proof that passes every invariant, with the requested device kind."""
    node = None if kind == "simulated" else "/dev/hidraw3"
    sysfs = {
        "physical": "/sys/devices/pci0000:00/0000:02:00.0/0003:3151:5038.000D",
        "virtual": "/sys/devices/virtual/misc/uhid/0003:3151:5054.0012",
        "simulated": None,
    }[kind]
    via = "simulated" if kind == "simulated" else "direct"
    image = {"bytes": 64, "sha256": "a" * 64, "fnv1a64": "0" * 16}
    return {
        "tool": "epomaker-accept",
        "tool_version": "0.1.0",
        "schema": 1,
        "simulated": kind == "simulated",
        "device_kind": kind,
        "mode": "run",
        "generated_unix": 1,
        "board": {
            "vendor_id": 0x3151,
            "product_id": 0x5038,
            "usb": "3151:5038",
            "model": "Fake Board",
            "model_candidates": ["Fake Board"],
            "catalog_family": family,
            "protocol_family": "yc500",
            "scope": "yc500",
            "variant": "yc500",
            "confirmed_by": 1,
            "config_collection": "usage_page 0xffff / usage 2",
            "usage_page": 0xFFFF,
            "usage": 2,
            "interface_number": 2,
            "wireless": False,
            "identify": {"opcode": 0x8F, "answered": True, "via": via, "prefix": [1, 2], "error": None},
        },
        "device": {"kind": kind, "node": node, "sysfs": sysfs, "driver": "hid-generic", "evidence": []},
        "snapshot": {
            "gets": 3,
            "answered": 3,
            "unanswered": [],
            "passes": 1,
            "attempts": 3,
            "image_bytes": 64,
            "image_sha256": image["sha256"],
            "micros": 1,
        },
        "backup": {
            "path": "/tmp/a.json",
            "sha256": "b" * 64,
            "bytes": 64,
            "pages": 4,
            "portable_path": "/tmp/a.epbak",
            "portable_sha256": "c" * 64,
            "portable_schema": 1,
            "unaddressable_slots": [],
        },
        "writes": [
            {
                "region": "slot 1",
                "profile": 0,
                "layer": "base",
                "slot": 1,
                "page": 0,
                "offset_in_page": 4,
                "opcode": 0x13,
                "before": [0, 0, 4, 0],
                "probe": [0, 0, 5, 0],
                "read_back": [0, 0, 5, 0],
                "restored": [0, 0, 4, 0],
                "byte_delta": 1,
                "read_back_status": "match",
                "restore_status": "match",
                "write_micros": 1,
                "read_back_micros": 1,
                "restore_micros": 1,
            }
        ],
        "steps": [{"name": "snapshot-initial", "kind": "get", "ok": True, "ms": 1, "micros": 1,
                   "reads": 3, "writes": 0, "opcodes": [0x8F], "detail": "3 GETs"}],
        "opcodes_used": [0x8F, 0x13],
        "initial_image": dict(image),
        "final_image": dict(image),
        "invariant": {
            "initial_equals_final": True,
            "writes": 1,
            "writes_read_back": 1,
            "destructive_opcodes": [],
            "single_write": True,
        },
        "result": "pass",
        "total_micros": 1,
        "notes": [],
    }


class Fixture:
    """A throwaway repository: inventory, report and proofs dir."""

    def __init__(self, root):
        self.root = root
        self.inventory = os.path.join(root, "inventory.json")
        self.report = os.path.join(root, "REPORT.md")
        self.mapping = os.path.join(root, "mapping.json")
        self.proofs = os.path.join(root, "proofs")
        os.makedirs(self.proofs)
        with open(self.mapping, "w", encoding="utf-8") as handle:
            json.dump({"records": []}, handle)

    # -- inventory ---------------------------------------------------------
    def write_inventory(self, records):
        with open(self.inventory, "w", encoding="utf-8") as handle:
            json.dump(records, handle, ensure_ascii=False)

    # -- report ------------------------------------------------------------
    def write_report(self, families):
        """families: {name: {"implemented": int, "gaps": int, "vectors": [(cmd, passed)]}}"""
        normalized = {name: {"implemented": 0, "gaps": 0, "vectors": []} for name in ALL_FAMILIES}
        normalized.update(families)
        lines = ["# Conformidade", "", "## Vetores por família", ""]
        for name in ALL_FAMILIES:
            data = normalized[name]
            lines.append(f"### `{name}`")
            lines.append("")
            lines.append(
                f"{len(data['vectors'])} vetores, {data['implemented']} comandos implementados, "
                f"{data['gaps']} lacunas declaradas."
            )
            lines.append("")
            lines.append("| comando | fio | semântica | proveniência |")
            lines.append("|---|---|---|---|")
            for command, passed in data["vectors"]:
                state = "ok" if passed else "FALHOU"
                lines.append(f"| `{command}` | {state} | {state} | src |")
            lines.append("")
            if data["gaps"]:
                lines.append("Lacunas declaradas:")
                lines.append("")
                lines.append("| comando | motivo |")
                lines.append("|---|---|")
                for index in range(data["gaps"]):
                    lines.append(f"| `GAP{index}` | não implementado |")
                lines.append("")
        with open(self.report, "w", encoding="utf-8") as handle:
            handle.write("\n".join(lines) + "\n")

    # -- proofs ------------------------------------------------------------
    def write_proof(self, name, payload):
        path = os.path.join(self.proofs, name)
        with open(path, "w", encoding="utf-8") as handle:
            json.dump(payload, handle)
        return path

    # -- run ---------------------------------------------------------------
    def run(self, *extra):
        argv = [
            "--inventory", self.inventory,
            "--report", self.report,
            "--proofs", self.proofs,
            "--mapping", self.mapping,
            *extra,
        ]
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = ruler.main(argv)
        return code, out.getvalue(), err.getvalue()


def two_family_fixture(root):
    """3 records in royuan, 1 in via — the canonical weighting fixture."""
    fixture = Fixture(root)
    fixture.write_inventory(
        [
            device("KiiBOOM 容园 v1 磁轴键盘"),
            device("EPOMAKER 容园 v1 键盘"),
            device("EPOMAKER 容园 v1 TKL"),
            device("QMK/VIA 客制化键盘", vendor_id=0x320F, product_id=0x5044),
        ]
    )
    fixture.write_report(
        {
            "royuan-codec": {
                "implemented": 2,
                "gaps": 2,
                "vectors": [("A", True), ("B", True)],
            },
            "via-codec": {"implemented": 1, "gaps": 0, "vectors": [("X", True)]},
        }
    )
    return fixture


class MissingInputTests(unittest.TestCase):
    def test_missing_inventory_refuses_without_a_number(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            os.remove(fixture.inventory)
            code, out, err = fixture.run()
            self.assertEqual(code, 2)
            self.assertIn("MISSING INPUT", err)
            self.assertNotIn("NÚMERO GERAL", out)

    def test_missing_report_refuses_without_a_number(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            os.remove(fixture.report)
            code, out, err = fixture.run()
            self.assertEqual(code, 2)
            self.assertIn("MISSING INPUT (report)", err)
            self.assertNotIn("NÚMERO GERAL", out)

    def test_inconsistent_report_is_refused(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            with open(fixture.report, encoding="utf-8") as handle:
                text = handle.read()
            # Claim two vectors but print one: the artifact contradicts itself.
            text = text.replace("2 vetores, 2 comandos implementados", "3 vetores, 2 comandos implementados")
            with open(fixture.report, "w", encoding="utf-8") as handle:
                handle.write(text)
            code, out, err = fixture.run()
            self.assertEqual(code, 2)
            self.assertIn("declara", err)
            self.assertNotIn("NÚMERO GERAL", out)

    def test_absent_proofs_dir_is_a_measured_zero_not_a_crash(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            shutil.rmtree(fixture.proofs)
            code, out, err = fixture.run()
            self.assertEqual(code, 0)
            self.assertIn("SEM PROVA FÍSICA", out)
            self.assertIn("NÚMERO GERAL", out)


class WeightingTests(unittest.TestCase):
    def test_product_of_three_tiers_with_catalogue_weights(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            fixture.write_proof("via.proof.json", proof("physical", "qmk-via"))
            code, out, err = fixture.run("--json")
            self.assertEqual(code, 0)
            result = json.loads(out)
            rows = {row["family"]: row for row in result["families"]}

            self.assertAlmostEqual(rows["royuan-codec"]["weight"], 0.75)
            self.assertAlmostEqual(rows["royuan-codec"]["implementation"], 0.50)
            self.assertAlmostEqual(rows["royuan-codec"]["conformance"], 1.00)
            self.assertAlmostEqual(rows["royuan-codec"]["physical"], 0.0)
            self.assertAlmostEqual(rows["royuan-codec"]["score"], 0.0)

            self.assertAlmostEqual(rows["via-codec"]["weight"], 0.25)
            self.assertAlmostEqual(rows["via-codec"]["score"], 1.0)

            # 0.75 * (0.5 * 1 * 0) + 0.25 * (1 * 1 * 1)
            self.assertAlmostEqual(result["totals"]["overall"], 0.25)

    def test_a_failed_vector_lowers_conformance(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            fixture.write_report(
                {
                    "royuan-codec": {
                        "implemented": 2,
                        "gaps": 0,
                        "vectors": [("A", True), ("B", False)],
                    },
                    "via-codec": {"implemented": 1, "gaps": 0, "vectors": [("X", True)]},
                }
            )
            fixture.write_proof("royuan.proof.json", proof("physical", "royuan-yc500"))
            code, out, err = fixture.run("--json")
            self.assertEqual(code, 0)
            result = json.loads(out)
            rows = {row["family"]: row for row in result["families"]}
            self.assertAlmostEqual(rows["royuan-codec"]["conformance"], 0.5)
            self.assertAlmostEqual(rows["royuan-codec"]["score"], 0.5)
            # 0.75 * 0.5 (royuan) + 0.25 * 0 (via has no physical proof)
            self.assertAlmostEqual(result["totals"]["overall"], 0.375)

    def test_unsupported_catalogue_share_drags_the_score(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = Fixture(root)
            fixture.write_inventory(
                [
                    device("EPOMAKER 容园 v1"),
                    device("sem classificação alguma", vendor_id=0x0AAA, product_id=0x0BBB),
                ]
            )
            fixture.write_report(
                {"royuan-codec": {"implemented": 1, "gaps": 0, "vectors": [("A", True)]}}
            )
            fixture.write_proof("royuan.proof.json", proof("physical", "royuan-yc500"))
            code, out, err = fixture.run("--json")
            self.assertEqual(code, 0)
            result = json.loads(out)
            self.assertEqual(result["unsupported"], {"Unknown": 1})
            self.assertAlmostEqual(result["totals"]["overall"], 0.5)

    def test_no_catalogue_records_for_a_codec_gives_it_zero_weight(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            fixture.write_report(
                {
                    "royuan-codec": {"implemented": 1, "gaps": 0, "vectors": [("A", True)]},
                    "sonix-codec": {"implemented": 2, "gaps": 0, "vectors": [("S1", True), ("S2", True)]},
                }
            )
            code, out, err = fixture.run("--json")
            result = json.loads(out)
            rows = {row["family"]: row for row in result["families"]}
            self.assertEqual(rows["sonix-codec"]["records"], 0)
            self.assertAlmostEqual(rows["sonix-codec"]["weight"], 0.0)
            self.assertGreater(rows["sonix-codec"]["implementation"], 0.0)
            # Its real implementation cannot inflate the total: weight 0.
            self.assertAlmostEqual(result["totals"]["implementation"], 1.0 * 0.0 + 0.75 * 1.0)


class ProofRefusalTests(unittest.TestCase):
    def test_virtual_and_simulated_are_refused_loudly(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            fixture.write_proof("uhid.proof.json", proof("virtual", "qmk-via"))
            fixture.write_proof("memory.proof.json", proof("simulated", "royuan-yc500"))
            code, out, err = fixture.run("--json")
            self.assertEqual(code, 0)
            result = json.loads(out)
            self.assertEqual(len(result["proofs"]["refused_not_hardware"]), 2)
            self.assertEqual(result["proofs"]["verified_physical"], [])
            self.assertAlmostEqual(result["totals"]["physical"], 0.0)
            self.assertAlmostEqual(result["totals"]["overall"], 0.0)

            code, table, err = fixture.run()
            self.assertIn("RECUSADO", table)
            self.assertIn("não é hardware", table)
            self.assertIn("2 prova(s)", table)

    def test_a_physical_label_on_a_uhid_path_is_invalid(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            tampered = proof("physical", "qmk-via")
            tampered["device"]["sysfs"] = "/sys/devices/virtual/misc/uhid/0003:3151:5054.0012"
            fixture.write_proof("fake-physical.proof.json", tampered)
            code, out, err = fixture.run("--json")
            result = json.loads(out)
            self.assertEqual(result["proofs"]["verified_physical"], [])
            self.assertEqual(len(result["proofs"]["invalid"]), 1)
            self.assertIn("device-kind-evidence", json.dumps(result["proofs"]["invalid"]))
            self.assertAlmostEqual(result["totals"]["overall"], 0.0)

    def test_a_tampered_image_does_not_count(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            tampered = proof("physical", "qmk-via")
            tampered["final_image"]["sha256"] = "d" * 64
            fixture.write_proof("tampered.proof.json", tampered)
            code, out, err = fixture.run("--json")
            result = json.loads(out)
            self.assertEqual(result["proofs"]["verified_physical"], [])
            codes = " ".join(result["proofs"]["invalid"][0]["problems"])
            self.assertIn("initial-final", codes)
            self.assertAlmostEqual(result["totals"]["overall"], 0.0)

    def test_a_valid_physical_proof_is_counted(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            fixture.write_proof("ok.proof.json", proof("physical", "qmk-via"))
            code, out, err = fixture.run("--json")
            result = json.loads(out)
            self.assertEqual(len(result["proofs"]["verified_physical"]), 1)
            self.assertEqual(
                result["proofs"]["verified_physical"][0]["codec_family"], "via-codec"
            )
            self.assertAlmostEqual(result["totals"]["physical"], 0.25)


class RegressionTests(unittest.TestCase):
    def test_regression_exits_non_zero(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            proof_path = fixture.write_proof("royuan.proof.json", proof("physical", "royuan-yc500"))
            snapshot = os.path.join(root, "snapshot.json")

            code, out, err = fixture.run("--save", snapshot)
            self.assertEqual(code, 0)
            with open(snapshot, encoding="utf-8") as handle:
                saved = json.load(handle)
            self.assertAlmostEqual(saved["score"], 0.375)

            os.remove(proof_path)  # lose the only physical evidence
            code, out, err = fixture.run("--compare", snapshot)
            self.assertEqual(code, 1)
            self.assertIn("REGRESSÃO", err + out)

    def test_an_unchanged_score_does_not_exit_non_zero(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            fixture.write_proof("royuan.proof.json", proof("physical", "royuan-yc500"))
            snapshot = os.path.join(root, "snapshot.json")
            self.assertEqual(fixture.run("--save", snapshot)[0], 0)
            code, out, err = fixture.run("--compare", snapshot)
            self.assertEqual(code, 0)
            self.assertNotIn("REGRESSÃO", err + out)

    def test_a_missing_snapshot_is_an_input_error(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            code, out, err = fixture.run("--compare", os.path.join(root, "nope.json"))
            self.assertEqual(code, 2)
            self.assertIn("snapshot", err)

    def test_an_improvement_does_not_exit_non_zero(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            snapshot = os.path.join(root, "snapshot.json")
            self.assertEqual(fixture.run("--save", snapshot)[0], 0)
            fixture.write_proof("via.proof.json", proof("physical", "qmk-via"))
            code, out, err = fixture.run("--compare", snapshot)
            self.assertEqual(code, 0)
            self.assertIn("delta", out)


class OutputTests(unittest.TestCase):
    def test_json_mode_prints_only_json(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            code, out, err = fixture.run("--json")
            self.assertEqual(code, 0)
            parsed = json.loads(out)  # would raise if the table leaked in
            self.assertEqual(parsed["schema"], ruler.SCHEMA)
            self.assertIn("totals", parsed)

    def test_table_carries_every_family_and_the_verdict(self):
        with tempfile.TemporaryDirectory() as root:
            fixture = two_family_fixture(root)
            code, out, err = fixture.run()
            self.assertEqual(code, 0)
            for family in ALL_FAMILIES:
                self.assertIn(family, out)
            self.assertIn("NÚMERO GERAL", out)
            self.assertIn("0.0%", out)

    def test_classification_matches_the_registry_authority_order(self):
        # Config class beats prose, prose beats vendor id.
        self.assertEqual(
            ruler.classify_record({"configClass": "ZE", "description": "容园 v1"}), "RoyuanGen2"
        )
        self.assertEqual(
            ruler.classify_record({"productNum": 3417, "description": "容园 v1"}), "RoyuanGen2"
        )
        self.assertEqual(
            ruler.classify_record({"vendorId": 0x0C45, "description": "AK820 Pro"}), "Sonix"
        )
        self.assertEqual(
            ruler.classify_record({"vendorId": 0x3151, "description": "华奋达 键盘"}), "Huafenda"
        )


if __name__ == "__main__":
    unittest.main(verbosity=2)
