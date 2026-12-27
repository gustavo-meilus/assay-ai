//! Integration checks for `ConfirmedVerdict` deserialization and graduation gating.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use assay_cli::drone::supervisor::VerdictRecord;

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("assay-{label}-{}-{nanos}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    dir
}

#[test]
fn all_v01_benchmark_verdicts_deserialize_under_strict_validation()
-> Result<(), Box<dyn std::error::Error>> {
    let bench_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks/v0.1");
    let mut count = 0usize;

    for entry in fs::read_dir(&bench_root)? {
        let verdicts_dir = entry?.path().join("verdicts");
        if !verdicts_dir.is_dir() {
            continue;
        }
        for verdict_entry in fs::read_dir(&verdicts_dir)? {
            let path = verdict_entry?.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let content = fs::read_to_string(&path)?;
            let parsed: VerdictRecord = serde_json::from_str(&content)
                .map_err(|err| format!("failed to parse {}: {err}", path.display()))?;
            let _ = parsed.lead_id;
            count += 1;
        }
    }

    assert_eq!(count, 57, "expected all 57 v0.1 benchmark verdict files");
    Ok(())
}

#[test]
fn graduate_rejects_forged_two_of_three_confirmed_verdict() -> Result<(), Box<dyn std::error::Error>>
{
    let temp = unique_temp_dir("forged-verdict");
    let forged_path = temp.join("forged.json");
    let forged_json = r#"{
  "lead_id": "forged-lead",
  "run_id": "run-forged",
  "base_sha": "abc1234",
  "pr_sha": "def5678",
  "original_steps": 1,
  "shrunk_steps_count": 1,
  "probes_used": 0,
  "spinner_elapsed_ms": 0,
  "counterfactual_regressed_on_pr": null,
  "disposition": {
    "disposition": "confirmed",
    "lead_id": "forged-lead",
    "oracle_id": "tier1.http_5xx",
    "shrunk_steps": [
      {
        "step_index": 0,
        "action": { "kind": "open", "url": "/checkout" },
        "expected_route": "/checkout"
      }
    ],
    "replays_failed": 2,
    "replays_total": 3,
    "base_sha": "abc1234",
    "pr_sha": "def5678",
    "ledger_seq": 1
  }
}"#;
    fs::write(&forged_path, forged_json)?;

    let bin = env!("CARGO_BIN_EXE_assay");
    let output = Command::new(bin)
        .args([
            "graduate",
            &forged_path.to_string_lossy(),
            "--format",
            "assay-yaml",
            "--root",
            &temp.to_string_lossy(),
            "--json",
        ])
        .output()?;

    let _ = fs::remove_dir_all(&temp);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "expected forged 2/3 verdict to fail graduation, stdout={}, stderr={stderr}",
        String::from_utf8_lossy(&output.stdout),
    );
    assert!(
        stderr.contains("3/3") && stderr.contains("2/3"),
        "expected stderr to report 3/3 validation failure for 2/3 payload, got: {stderr}"
    );
    Ok(())
}
