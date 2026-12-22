//! Public assurance CLI controls (ADR-0022).

use std::process::Command;

fn auth_fixture_hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

struct SignedBatchFixture {
    root: std::path::PathBuf,
    trust: std::path::PathBuf,
    base: String,
    target: String,
    source: String,
}

impl SignedBatchFixture {
    fn create() -> Self {
        Self::create_with_packet(false)
    }

    fn create_with_packet(use_real_packet: bool) -> Self {
        let root = fixture();
        let source = "crates/liminal-source/src/view.rs".to_owned();
        let source_path = root.join(&source);
        std::fs::create_dir_all(source_path.parent().unwrap()).unwrap();
        let mut source_lines = vec!["pub fn fixture_logic() {".to_owned()];
        while source_lines.len() < 58 {
            source_lines.push(String::new());
        }
        source_lines.extend(["    &self.basis".to_owned(), "}".to_owned()]);
        std::fs::write(&source_path, format!("{}\n", source_lines.join("\n"))).unwrap();
        let packet_path = root.join("conformance/haqp/packet.json");
        std::fs::create_dir_all(packet_path.parent().unwrap()).unwrap();
        if use_real_packet {
            let packet_template = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../conformance/haqp/packet.json");
            std::fs::copy(packet_template, &packet_path).unwrap();
        } else {
            std::fs::write(
                &packet_path,
                serde_json::to_vec_pretty(&serde_json::json!({
                    "mutants": [{
                        "id": "P1-M008",
                        "source": "crates/liminal-source/src/view.rs:59"
                    }]
                }))
                .unwrap(),
            )
            .unwrap();
        }
        fixture_git(&root, &["init", "--quiet"]);
        fixture_git(&root, &["add", "."]);
        fixture_git(&root, &["commit", "--quiet", "-m", "authorization fixture"]);
        let base = fixture_git(&root, &["rev-parse", "HEAD"]);
        let trust =
            std::env::temp_dir().join(format!("liminal-test-trust-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir(&trust).unwrap();
        let generated = Command::new("ssh-keygen")
            .args([
                "-q",
                "-t",
                "ed25519",
                "-N",
                "",
                "-C",
                "disposable-assurance-test",
                "-f",
            ])
            .arg(trust.join("test-key"))
            .output()
            .unwrap();
        assert!(
            generated.status.success(),
            "disposable key generation failed"
        );
        let public = std::fs::read_to_string(trust.join("test-key.pub")).unwrap();
        let signers = format!("fixture {public}");
        std::fs::write(trust.join("allowed_signers"), &signers).unwrap();
        let executable = std::fs::read(env!("CARGO_BIN_EXE_liminal-xtask")).unwrap();
        let tool_hash = auth_fixture_hash(&executable);
        let tool_revision = "1".repeat(40); // External fixture attestation, not this binary's Git HEAD.
        let git_dir = root.join(".git").canonicalize().unwrap();
        let policy = serde_json::to_vec(&serde_json::json!({
            "schema_version": 1, "repository_git_dir": git_dir,
            "change_class": "coordinate-only", "tool_revision": tool_revision,
            "tool_sha256": tool_hash
        }))
        .unwrap();
        let policy_hash = auth_fixture_hash(&policy);
        std::fs::write(trust.join("policy.json"), &policy).unwrap();
        let batch = serde_json::to_vec(&serde_json::json!({
            "schema_version": 1, "id": "fixture-batch", "policy_sha256": policy_hash,
            "base_commit": base, "change_class": "coordinate-only",
            "tool_revision": tool_revision, "tool_sha256": tool_hash,
            "targets": ["P1-M008"]
        }))
        .unwrap();
        std::fs::write(trust.join("batch.json"), &batch).unwrap();
        std::fs::write(trust.join("trust.json"), serde_json::to_vec(&serde_json::json!({
            "schema_version": 1, "enabled": true, "principal": "fixture",
            "repository_git_dir": git_dir, "policy_sha256": policy_hash,
            "batch_sha256": auth_fixture_hash(&batch), "tool_revision": tool_revision,
            "tool_sha256": tool_hash, "allowed_signers_sha256": auth_fixture_hash(signers.as_bytes())
        })).unwrap()).unwrap();
        let fixture = Self {
            root,
            trust,
            base,
            target: "P1-M008".to_owned(),
            source,
        };
        fixture.sign("policy.json", "liminal.assurance.policy.v1");
        fixture.sign("batch.json", "liminal.assurance.batch.v1");
        fixture
    }

    fn sign(&self, filename: &str, namespace: &str) {
        let signature = self.trust.join(format!("{filename}.sig"));
        if signature.exists() {
            std::fs::remove_file(&signature).unwrap();
        }
        let output = Command::new("ssh-keygen")
            .args(["-Y", "sign", "-n", namespace, "-f"])
            .arg(self.trust.join("test-key"))
            .arg(self.trust.join(filename))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "disposable signature generation failed"
        );
    }

    fn command(&self) -> Command {
        self.command_with_trust(&self.trust)
    }

    fn command_with_trust(&self, trust: &std::path::Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"));
        command
            .current_dir(&self.root)
            .args([
                "assurance",
                "amend",
                "check",
                "--authorization-only",
                "--trust-root",
            ])
            .arg(trust)
            .arg("--policy")
            .arg(self.trust.join("policy.json"))
            .arg("--policy-signature")
            .arg(self.trust.join("policy.json.sig"))
            .arg("--batch")
            .arg(self.trust.join("batch.json"))
            .arg("--batch-signature")
            .arg(self.trust.join("batch.json.sig"))
            .args(["--base", &self.base, "--target", &self.target]);
        command
    }

    fn candidate_command(&self, candidate: &str) -> Command {
        let mut command = self.command();
        command
            .args(["--candidate", candidate, "--source"])
            .arg(&self.source)
            .args(["--line", "59", "--anchor", "    &self.basis"]);
        command
    }

    fn candidate_command_with_review(&self, candidate: &str, receipt: &std::path::Path) -> Command {
        let mut command = self.candidate_command(candidate);
        command.args(["--review-receipt"]).arg(receipt);
        command
    }

    fn apply_command(
        &self,
        candidate: &str,
        receipt: Option<&std::path::Path>,
        output: &std::path::Path,
    ) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"));
        command
            .current_dir(&self.root)
            .args([
                "assurance",
                "amend",
                "apply",
                "--authorization-only",
                "--trust-root",
            ])
            .arg(&self.trust)
            .args(["--policy"])
            .arg(self.trust.join("policy.json"))
            .args(["--policy-signature"])
            .arg(self.trust.join("policy.json.sig"))
            .args(["--batch"])
            .arg(self.trust.join("batch.json"))
            .args(["--batch-signature"])
            .arg(self.trust.join("batch.json.sig"))
            .args([
                "--base",
                &self.base,
                "--target",
                &self.target,
                "--candidate",
                candidate,
            ])
            .args(["--source"])
            .arg(&self.source)
            .args(["--line", "59", "--anchor", "    &self.basis"]);
        if let Some(receipt) = receipt {
            command.args(["--review-receipt"]).arg(receipt);
        }
        command.args(["--output"]).arg(output);
        command
    }

    fn make_coordinate_candidate(&self) -> String {
        let source_path = self.root.join(&self.source);
        let mut source_lines: Vec<_> = std::fs::read_to_string(&source_path)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        // Packet coordinate mirrors this two-line relocation: 59 becomes 61.
        source_lines.insert(0, String::new());
        source_lines.insert(0, String::new());
        std::fs::write(&source_path, format!("{}\n", source_lines.join("\n"))).unwrap();
        let packet_path = self.root.join("conformance/haqp/packet.json");
        let packet = std::fs::read_to_string(&packet_path).unwrap().replace(
            "crates/liminal-source/src/view.rs:59",
            "crates/liminal-source/src/view.rs:61",
        );
        std::fs::write(packet_path, packet).unwrap();
        fixture_git(&self.root, &["add", "."]);
        fixture_git(&self.root, &["commit", "--quiet", "-m", "coordinate move"]);
        fixture_git(&self.root, &["rev-parse", "HEAD"])
    }

    fn write_review(&self, candidate: &str) -> std::path::PathBuf {
        let output = Command::new("git")
            .current_dir(&self.root)
            .args([
                "diff",
                "--no-ext-diff",
                "--binary",
                "--full-index",
                &self.base,
                candidate,
                "--",
                &self.source,
                "conformance/haqp/packet.json",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "fixture patch lookup failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let path = self.trust.join("review.json");
        std::fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "schema_version": 1,
                "reviewer": "fixture-reviewer",
                "backend": "lamu",
                "base_commit": self.base,
                "candidate_commit": candidate,
                "target": self.target,
                "patch_sha256": auth_fixture_hash(&output.stdout),
                "verdict": "pass",
                "unresolved_verified_findings": 0,
                "findings": []
            }))
            .unwrap(),
        )
        .unwrap();
        path
    }

    fn rewrite(&self, name: &str, change: impl FnOnce(&mut serde_json::Value)) {
        let path = self.trust.join(name);
        let mut value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        change(&mut value);
        std::fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
    }

    fn repin(&self, filename: &str, field: &str) {
        let hash = auth_fixture_hash(&std::fs::read(self.trust.join(filename)).unwrap());
        self.rewrite("trust.json", |value| value[field] = hash.into());
    }

    fn finish(self) {
        std::fs::remove_dir_all(self.root).unwrap();
        std::fs::remove_dir_all(self.trust).unwrap();
    }
}

struct FixtureWorktreeCleanup {
    root: std::path::PathBuf,
    output: std::path::PathBuf,
}

impl Drop for FixtureWorktreeCleanup {
    fn drop(&mut self) {
        if self.output.exists() {
            let _ = Command::new("git")
                .current_dir(&self.root)
                .args(["worktree", "remove", "--force"])
                .arg(&self.output)
                .output();
        }
    }
}

#[test]
fn signed_batch_authenticates_scope_without_authorizing_apply() {
    let fixture = SignedBatchFixture::create();
    let output = fixture.command().output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["batch_authenticated"], true);
    assert_eq!(value["apply_authorized"], false);
    assert_eq!(value["independent_review"], "not-established");
    assert_eq!(value["batch_id"], "fixture-batch");
    assert_eq!(fixture_git(&fixture.root, &["status", "--porcelain"]), "");
    fixture.finish();
}

fn assert_auth_refusal(mut command: Command, expected: &str) {
    let output = command.output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && stderr.contains(expected),
        "expected {expected}: {stderr}"
    );
    assert!(
        output.stdout.is_empty(),
        "refusal must not emit authentication success"
    );
}

#[cfg(unix)]
fn assert_auth_success_with_timeout(mut command: Command) {
    use std::time::{Duration, Instant};

    command.stdout(std::process::Stdio::null());
    command.stderr(std::process::Stdio::null());
    let mut child = command.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "large signed batch failed: {status}");
            return;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("large signed batch verification timed out");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn signed_batch_rejects_wrong_signature_namespaces() {
    for (file, wrong, expected) in [
        (
            "policy.json",
            "liminal.assurance.batch.v1",
            "liminal.assurance.policy.v1",
        ),
        (
            "batch.json",
            "liminal.assurance.policy.v1",
            "liminal.assurance.batch.v1",
        ),
    ] {
        let fixture = SignedBatchFixture::create();
        fixture.sign(file, wrong);
        assert_auth_refusal(
            fixture.command(),
            &format!("signature verification failed for {expected}"),
        );
        fixture.finish();
    }
}

#[test]
fn signed_batch_verifies_exact_bytes_even_after_external_digest_repin() {
    let fixture = SignedBatchFixture::create();
    let path = fixture.trust.join("batch.json");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.push(b'\n');
    std::fs::write(path, bytes).unwrap();
    fixture.repin("batch.json", "batch_sha256");
    assert_auth_refusal(
        fixture.command(),
        "signature verification failed for liminal.assurance.batch.v1",
    );
    fixture.finish();
}

#[cfg(unix)]
#[test]
fn signed_batch_verifies_payload_larger_than_pipe_buffer() {
    let fixture = SignedBatchFixture::create();
    fixture.rewrite("batch.json", |value| {
        value["id"] = "x".repeat(131_072).into();
    });
    fixture.repin("batch.json", "batch_sha256");
    fixture.sign("batch.json", "liminal.assurance.batch.v1");
    assert_auth_success_with_timeout(fixture.command());
    fixture.finish();
}

#[test]
fn signed_batch_binds_exact_closed_registry_and_packet_move() {
    let fixture = SignedBatchFixture::create();
    let candidate = fixture.make_coordinate_candidate();
    let output = fixture.candidate_command(&candidate).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["registry_binding"], "verified");
    assert_eq!(value["apply_authorized"], false);
    fixture.finish();
}

#[test]
fn signed_batch_binds_independent_review_receipt_to_exact_patch() {
    let fixture = SignedBatchFixture::create();
    let candidate = fixture.make_coordinate_candidate();
    let receipt = fixture.write_review(&candidate);
    let output = fixture
        .candidate_command_with_review(&candidate, &receipt)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["registry_binding"], "verified");
    assert_eq!(value["independent_review"], "receipt-verified");
    assert_eq!(value["apply_authorized"], false);
    assert_eq!(value["review_receipt_sha256"].as_str().unwrap().len(), 64);
    fixture.finish();
}

#[test]
fn signed_batch_apply_uses_fresh_worktree_and_leaves_source_checkout_untouched() {
    let fixture = SignedBatchFixture::create_with_packet(true);
    let candidate = fixture.make_coordinate_candidate();
    let receipt = fixture.write_review(&candidate);
    let output =
        std::env::temp_dir().join(format!("liminal-assurance-apply-{}", uuid::Uuid::now_v7()));
    let cleanup = FixtureWorktreeCleanup {
        root: fixture.root.clone(),
        output: output.clone(),
    };
    let result = fixture
        .apply_command(&candidate, Some(&receipt), &output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(value["batch_authenticated"], true);
    assert_eq!(value["apply_authorized"], true);
    assert_eq!(value["independent_review"], "receipt-verified");
    assert_eq!(value["committed"], false);
    assert_eq!(value["pushed"], false);
    assert_eq!(value["signed"], false);
    assert_eq!(value["isolated_worktree"], output.to_str().unwrap());
    assert_eq!(value["packet_digest"].as_str().unwrap().len(), 64);
    assert_eq!(
        fixture_git(&fixture.root, &["rev-parse", "HEAD"]),
        candidate
    );
    assert_eq!(fixture_git(&fixture.root, &["status", "--porcelain"]), "");
    let candidate_diff = Command::new("git")
        .current_dir(&output)
        .args([
            "diff",
            "--no-ext-diff",
            "--binary",
            "--full-index",
            "--cached",
            &candidate,
            "--",
        ])
        .output()
        .unwrap();
    assert!(candidate_diff.status.success());
    assert_eq!(candidate_diff.stdout, [] as [u8; 0]);
    drop(cleanup);
    fixture.finish();
}

#[test]
fn signed_batch_apply_requires_review_and_fresh_destination() {
    let fixture = SignedBatchFixture::create();
    let candidate = fixture.make_coordinate_candidate();
    let missing_review_output = std::env::temp_dir().join(format!(
        "liminal-assurance-apply-missing-{}",
        uuid::Uuid::now_v7()
    ));
    assert_auth_refusal(
        fixture.apply_command(&candidate, None, &missing_review_output),
        "isolated apply requires a verified review receipt",
    );
    assert!(!missing_review_output.exists());
    let receipt = fixture.write_review(&candidate);
    let existing = std::env::temp_dir().join(format!(
        "liminal-assurance-apply-existing-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir(&existing).unwrap();
    assert_auth_refusal(
        fixture.apply_command(&candidate, Some(&receipt), &existing),
        "isolated apply output already exists",
    );
    std::fs::remove_dir_all(existing).unwrap();
    let inside = fixture.root.join("isolated-apply");
    assert_auth_refusal(
        fixture.apply_command(&candidate, Some(&receipt), &inside),
        "trust or verification scratch is inside repository scope",
    );
    assert!(!inside.exists());
    fixture.finish();
}

#[test]
fn signed_batch_rejects_substituted_review_receipts() {
    for (field, value, expected) in [
        (
            "patch_sha256",
            serde_json::json!("0".repeat(64)),
            "review receipt patch digest mismatch",
        ),
        (
            "candidate_commit",
            serde_json::json!("0".repeat(40)),
            "review receipt scope mismatch",
        ),
        (
            "verdict",
            serde_json::json!("fail"),
            "review receipt is not a pass",
        ),
        (
            "unresolved_verified_findings",
            serde_json::json!(1),
            "review receipt has unresolved verified findings",
        ),
        (
            "extra",
            serde_json::json!(true),
            "invalid external review receipt",
        ),
    ] {
        let fixture = SignedBatchFixture::create();
        let candidate = fixture.make_coordinate_candidate();
        let receipt = fixture.write_review(&candidate);
        fixture.rewrite("review.json", |review| review[field] = value);
        assert_auth_refusal(
            fixture.candidate_command_with_review(&candidate, &receipt),
            expected,
        );
        fixture.finish();
    }
}

#[test]
fn signed_batch_rejects_unresolved_or_unreproduced_review_findings() {
    for (finding, expected) in [
        (
            serde_json::json!({
                "id": "R-1",
                "classification": "caught_violation",
                "independently_reproduced": false,
                "resolved": false
            }),
            "review receipt has unresolved finding",
        ),
        (
            serde_json::json!({
                "id": "R-1",
                "classification": "verified_defect",
                "independently_reproduced": false,
                "resolved": true
            }),
            "verified review finding lacks independent reproduction",
        ),
    ] {
        let fixture = SignedBatchFixture::create();
        let candidate = fixture.make_coordinate_candidate();
        let receipt = fixture.write_review(&candidate);
        fixture.rewrite("review.json", |review| {
            review["findings"] = vec![finding].into();
        });
        assert_auth_refusal(
            fixture.candidate_command_with_review(&candidate, &receipt),
            expected,
        );
        fixture.finish();
    }
}

#[test]
fn signed_batch_rejects_review_receipt_outside_trust_root() {
    let fixture = SignedBatchFixture::create();
    let candidate = fixture.make_coordinate_candidate();
    let receipt = fixture.write_review(&candidate);
    let outside = fixture
        .trust
        .parent()
        .unwrap()
        .join(format!("liminal-review-outside-{}", uuid::Uuid::now_v7()));
    std::fs::copy(&receipt, &outside).unwrap();
    assert_auth_refusal(
        fixture.candidate_command_with_review(&candidate, &outside),
        "review receipt must be under external trust root",
    );
    std::fs::remove_file(outside).unwrap();
    fixture.finish();
}

#[test]
fn signed_batch_rejects_review_receipt_under_trust_root_prefix_sibling() {
    let fixture = SignedBatchFixture::create();
    let candidate = fixture.make_coordinate_candidate();
    let receipt = fixture.write_review(&candidate);
    let sibling = std::path::PathBuf::from(format!("{}-sibling", fixture.trust.to_string_lossy()));
    std::fs::create_dir(&sibling).unwrap();
    let outside = sibling.join("review.json");
    std::fs::copy(&receipt, &outside).unwrap();
    assert_auth_refusal(
        fixture.candidate_command_with_review(&candidate, &outside),
        "review receipt must be under external trust root",
    );
    std::fs::remove_dir_all(sibling).unwrap();
    fixture.finish();
}

#[test]
fn signed_batch_rejects_extra_packet_or_tree_changes() {
    for extra in ["packet", "tree"] {
        let fixture = SignedBatchFixture::create();
        let source_path = fixture.root.join(&fixture.source);
        let mut source_lines: Vec<_> = std::fs::read_to_string(&source_path)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        source_lines.insert(0, String::new());
        source_lines.insert(0, String::new());
        std::fs::write(&source_path, format!("{}\n", source_lines.join("\n"))).unwrap();
        let packet_path = fixture.root.join("conformance/haqp/packet.json");
        let mut packet = std::fs::read_to_string(&packet_path).unwrap().replace(
            "crates/liminal-source/src/view.rs:59",
            "crates/liminal-source/src/view.rs:61",
        );
        if extra == "packet" {
            packet = packet.replacen("{\n", "{\n  \"extra\": true,\n", 1);
            std::fs::write(&packet_path, packet).unwrap();
        } else {
            std::fs::write(&packet_path, packet).unwrap();
            std::fs::write(fixture.root.join("unrelated.txt"), "unrelated\n").unwrap();
        }
        fixture_git(&fixture.root, &["add", "."]);
        fixture_git(
            &fixture.root,
            &["commit", "--quiet", "-m", "invalid coordinate move"],
        );
        let candidate = fixture_git(&fixture.root, &["rev-parse", "HEAD"]);
        assert_auth_refusal(
            fixture.candidate_command(&candidate),
            if extra == "packet" {
                "candidate packet diff is not one exact source-coordinate replacement"
            } else {
                "candidate diff contains non-modification status"
            },
        );
        fixture.finish();
    }
}

#[test]
fn signed_batch_rejects_partial_registry_binding_group() {
    let fixture = SignedBatchFixture::create();
    let mut command = fixture.command();
    command.args(["--candidate", &fixture.base]);
    assert_auth_refusal(
        command,
        "candidate, source, line and anchor must be supplied together",
    );
    fixture.finish();
}

#[test]
fn signed_batch_rejects_review_receipt_without_registry_binding() {
    let fixture = SignedBatchFixture::create();
    let mut command = fixture.command();
    command
        .args(["--review-receipt"])
        .arg(fixture.trust.join("missing-review.json"));
    assert_auth_refusal(
        command,
        "review receipt requires complete registry binding inputs",
    );
    fixture.finish();
}

#[test]
fn signed_batch_rejects_source_outside_closed_registry() {
    let fixture = SignedBatchFixture::create();
    let mut command = fixture.command();
    command
        .args(["--candidate", &fixture.base, "--source"])
        .arg("src/lib.rs")
        .args(["--line", "1", "--anchor", "pub fn example() {}"]);
    assert_auth_refusal(command, "source path does not match closed registry");
    fixture.finish();
}

#[test]
fn signed_batch_refuses_revoked_pins_wrong_tool_and_wrong_scope() {
    for (field, value, expected) in [
        ("enabled", serde_json::json!(false), "trust disabled"),
        (
            "batch_sha256",
            serde_json::json!("0".repeat(64)),
            "inactive batch digest",
        ),
        (
            "policy_sha256",
            serde_json::json!("0".repeat(64)),
            "inactive policy digest",
        ),
        (
            "tool_sha256",
            serde_json::json!("0".repeat(64)),
            "maintenance executable pin mismatch",
        ),
        (
            "tool_revision",
            serde_json::json!("2".repeat(40)),
            "signed tool pin mismatch",
        ),
        (
            "repository_git_dir",
            serde_json::json!("unrelated-repository"),
            "repository scope mismatch",
        ),
        (
            "allowed_signers_sha256",
            serde_json::json!("0".repeat(64)),
            "signer pin mismatch",
        ),
    ] {
        let fixture = SignedBatchFixture::create();
        fixture.rewrite("trust.json", |v| v[field] = value);
        assert_auth_refusal(fixture.command(), expected);
        fixture.finish();
    }
}

#[test]
fn signed_batch_refuses_out_of_scope_base_and_target() {
    let mut fixture = SignedBatchFixture::create();
    let base = fixture.base.clone();
    fixture.base = "0".repeat(40);
    assert_auth_refusal(fixture.command(), "batch base mismatch");
    fixture.base = base;
    fixture.target = "P1-M002".to_owned();
    assert_auth_refusal(fixture.command(), "target outside authorized batch");
    fixture.finish();
}

#[test]
fn signed_batch_refuses_semantic_scope_unknown_fields_and_duplicate_targets() {
    for (field, value, expected) in [
        (
            "change_class",
            serde_json::json!("semantic"),
            "non-coordinate authority refused",
        ),
        (
            "targets",
            serde_json::json!(["P1-M008", "P1-M008"]),
            "invalid or duplicate batch targets",
        ),
        (
            "targets",
            serde_json::json!(["*"]),
            "invalid or duplicate batch targets",
        ),
        ("reviewed", serde_json::json!(true), "invalid signed batch"),
    ] {
        let fixture = SignedBatchFixture::create();
        fixture.rewrite("batch.json", |v| v[field] = value);
        fixture.repin("batch.json", "batch_sha256");
        fixture.sign("batch.json", "liminal.assurance.batch.v1");
        assert_auth_refusal(fixture.command(), expected);
        fixture.finish();
    }
}

#[test]
fn signed_batch_refuses_trust_inside_any_worktree() {
    let fixture = SignedBatchFixture::create();
    let inside = fixture.root.join("candidate-trust");
    std::fs::create_dir(&inside).unwrap();
    assert_auth_refusal(
        fixture.command_with_trust(&inside),
        "inside repository scope",
    );
    let linked =
        std::env::temp_dir().join(format!("liminal-linked-trust-{}", uuid::Uuid::now_v7()));
    fixture_git(
        &fixture.root,
        &[
            "worktree",
            "add",
            "--detach",
            linked.to_str().unwrap(),
            &fixture.base,
        ],
    );
    assert_auth_refusal(
        fixture.command_with_trust(&linked),
        "inside repository scope",
    );
    fixture_git(
        &fixture.root,
        &["worktree", "remove", "--force", linked.to_str().unwrap()],
    );
    fixture.finish();
}

#[test]
fn signed_batch_refuses_a_signature_from_an_unenrolled_key() {
    let fixture = SignedBatchFixture::create();
    let foreign = fixture.trust.join("unenrolled-test-key");
    let generated = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&foreign)
        .output()
        .unwrap();
    assert!(generated.status.success());
    std::fs::remove_file(fixture.trust.join("batch.json.sig")).unwrap();
    let signed = Command::new("ssh-keygen")
        .args(["-Y", "sign", "-n", "liminal.assurance.batch.v1", "-f"])
        .arg(foreign)
        .arg(fixture.trust.join("batch.json"))
        .output()
        .unwrap();
    assert!(signed.status.success());
    assert_auth_refusal(
        fixture.command(),
        "signature verification failed for liminal.assurance.batch.v1",
    );
    fixture.finish();
}

#[test]
fn signed_batch_refuses_an_unenrolled_principal_and_duplicate_trust_fields() {
    let fixture = SignedBatchFixture::create();
    fixture.rewrite("trust.json", |v| v["principal"] = "unenrolled".into());
    assert_auth_refusal(
        fixture.command(),
        "signature verification failed for liminal.assurance.policy.v1",
    );
    let path = fixture.trust.join("trust.json");
    let original = std::fs::read_to_string(&path).unwrap();
    let duplicate = original.replacen('{', "{\"enabled\":true,", 1);
    std::fs::write(path, duplicate).unwrap();
    assert_auth_refusal(fixture.command(), "duplicate field");
    fixture.finish();
}

#[test]
fn signed_batch_check_without_partial_mode_cannot_claim_full_admission() {
    let fixture = SignedBatchFixture::create();
    let partial = fixture.command();
    let mut full = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"));
    full.current_dir(&fixture.root)
        .args(partial.get_args().filter(|a| *a != "--authorization-only"));
    assert_auth_refusal(full, "full amendment admission unavailable");
    fixture.finish();
}

#[cfg(unix)]
#[test]
fn signed_batch_preserves_trailing_space_in_repository_identity() {
    let fixture = SignedBatchFixture::create();
    let metadata = fixture.root.join("metadata ");
    fixture_git(
        &fixture.root,
        &["init", "--separate-git-dir", metadata.to_str().unwrap()],
    );
    assert_eq!(
        fixture_git(&fixture.root, &["cat-file", "-t", &fixture.base]),
        "commit"
    );
    let canonical = metadata.canonicalize().unwrap();
    fixture.rewrite("policy.json", |v| {
        v["repository_git_dir"] = serde_json::json!(canonical);
    });
    fixture.repin("policy.json", "policy_sha256");
    let policy_hash = auth_fixture_hash(&std::fs::read(fixture.trust.join("policy.json")).unwrap());
    fixture.rewrite("batch.json", |v| v["policy_sha256"] = policy_hash.into());
    fixture.repin("batch.json", "batch_sha256");
    fixture.rewrite("trust.json", |v| {
        v["repository_git_dir"] = serde_json::json!(canonical);
    });
    fixture.sign("policy.json", "liminal.assurance.policy.v1");
    fixture.sign("batch.json", "liminal.assurance.batch.v1");
    let output = fixture.command().output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    fixture.finish();
}

fn fixture_git(root: &std::path::Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .args(["-c", "init.templateDir="])
        .arg("-c")
        .arg(format!(
            "core.hooksPath={}",
            root.join("disabled-fixture-hooks").display()
        ))
        .args([
            "-c",
            "user.name=Assurance Fixture",
            "-c",
            "user.email=fixture@invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

#[test]
fn coordinate_proposal_binds_committed_versions_without_authorizing_apply() {
    let root = fixture();
    fixture_git(&root, &["init", "--quiet"]);
    std::fs::write(
        root.join("src/lib.rs"),
        "pub fn example() -> bool {\n    false\n}\n",
    )
    .unwrap();
    fixture_git(&root, &["add", "."]);
    fixture_git(&root, &["commit", "--quiet", "-m", "base"]);
    let base = fixture_git(&root, &["rev-parse", "HEAD"]);
    std::fs::write(
        root.join("src/lib.rs"),
        "\n\npub fn example() -> bool {\n    false\n}\n",
    )
    .unwrap();
    fixture_git(&root, &["add", "src/lib.rs"]);
    fixture_git(&root, &["commit", "--quiet", "-m", "move"]);
    let candidate = fixture_git(&root, &["rev-parse", "HEAD"]);
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args([
            "assurance",
            "amend",
            "propose",
            "--base",
            &base,
            "--candidate",
            &candidate,
            "--source",
            "src/lib.rs",
            "--line",
            "2",
            "--anchor",
            "    false",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let proposal: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(proposal["base_commit"], base);
    assert_eq!(proposal["candidate_commit"], candidate);
    assert_eq!(proposal["old_line"], 2);
    assert_eq!(proposal["new_line"], 4);
    assert_eq!(proposal["authority"], "none");
    assert_eq!(proposal["status"], "proposal-only");
    assert_eq!(fixture_git(&root, &["status", "--porcelain"]), "");
    std::fs::remove_dir_all(root).unwrap();
}

fn fixture() -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("liminal-assurance-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(root.join("docs/execution")).unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("verification/assurance")).unwrap();
    std::fs::write(root.join("docs/execution/00-protocol.md"), "fixture").unwrap();
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn example() {}\n").unwrap();
    std::fs::write(root.join("authority.md"), "# AUTH-1\n").unwrap();
    std::fs::write(root.join("verification/assurance/catalog.json"), serde_json::to_vec_pretty(&serde_json::json!({
        "schema_version": 1,
        "profiles": {
            "development": ["style", "assurance"],
            "merge": ["style", "lint", "tracked-sizes", "fuzz-lock", "bootstrap", "proof-support", "nextest", "host", "partition", "threaded", "doctest", "docs", "deny", "inventory", "canaries", "resource-run", "resource-lint", "assurance"],
            "portability": ["nextest", "doctest"],
            "scheduled": ["advisories", "beta"],
            "qualification": ["haqp"]
        },
        "families": [{
            "id": "fixture", "owner": "maintainer", "source_areas": ["src"],
            "targets": ["Cargo.toml::lib::fixture"],
            "references": [{"path":"authority.md", "anchor":"AUTH-1"}],
            "review_triggers": ["interface", "phase-gate"],
            "profiles": ["merge", "portability"],
            "platforms": ["linux", "macos", "windows"]
        }]
    })).unwrap()).unwrap();
    let generated = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args(["assurance", "generate-workflows"])
        .output()
        .unwrap();
    assert!(
        generated.status.success(),
        "{}",
        String::from_utf8_lossy(&generated.stderr)
    );
    root
}

#[test]
fn coordinate_proposal_refuses_git_repository_redirection() {
    let root = fixture();
    let foreign = fixture();
    fixture_git(&root, &["init", "--quiet"]);
    fixture_git(&foreign, &["init", "--quiet"]);
    std::fs::write(
        foreign.join("src/lib.rs"),
        "pub fn example() -> bool {\n    false\n}\n",
    )
    .unwrap();
    fixture_git(&foreign, &["add", "."]);
    fixture_git(&foreign, &["commit", "--quiet", "-m", "foreign"]);
    let revision = fixture_git(&foreign, &["rev-parse", "HEAD"]);
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .env("GIT_DIR", foreign.join(".git"))
        .args([
            "assurance",
            "amend",
            "propose",
            "--base",
            &revision,
            "--candidate",
            &revision,
            "--source",
            "src/lib.rs",
            "--line",
            "2",
            "--anchor",
            "    false",
        ])
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "foreign repository silently supplied source: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("committed source lookup failed"));
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(foreign).unwrap();
}

#[test]
fn coordinate_proposal_refuses_changed_ambiguous_and_nonexpression_targets() {
    for (old, new, anchor, expected) in [
        (
            "pub fn example() -> bool {\n    false\n}\n",
            "pub fn renamed() -> bool {\n    false\n}\n",
            "    false",
            "enclosing implementation changed",
        ),
        (
            "pub fn example() -> bool {\n    false\n}\n",
            "pub fn example() -> bool {\n    false\n}\npub fn other() -> bool {\n    false\n}\n",
            "    false",
            "ambiguous candidate target",
        ),
        (
            "pub fn example() -> bool {\n    // false\n    true\n}\n",
            "\npub fn example() -> bool {\n    // false\n    true\n}\n",
            "    // false",
            "whole-line expression",
        ),
        (
            "pub fn example() -> bool {\n    false\n}\n",
            "pub fn example() -> bool {\n    true\n}\n",
            "    false",
            "missing or ambiguous candidate target",
        ),
        (
            "pub fn example() -> bool {\n    false\n}\n",
            "\nnot valid rust",
            "    false",
            "missing or ambiguous candidate target",
        ),
    ] {
        let root = fixture();
        fixture_git(&root, &["init", "--quiet"]);
        std::fs::write(root.join("src/lib.rs"), old).unwrap();
        fixture_git(&root, &["add", "."]);
        fixture_git(&root, &["commit", "--quiet", "-m", "base"]);
        let base = fixture_git(&root, &["rev-parse", "HEAD"]);
        std::fs::write(root.join("src/lib.rs"), new).unwrap();
        fixture_git(&root, &["add", "src/lib.rs"]);
        fixture_git(&root, &["commit", "--quiet", "-m", "candidate"]);
        let candidate = fixture_git(&root, &["rev-parse", "HEAD"]);
        let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
            .current_dir(&root)
            .args([
                "assurance",
                "amend",
                "propose",
                "--base",
                &base,
                "--candidate",
                &candidate,
                "--source",
                "src/lib.rs",
                "--line",
                "2",
                "--anchor",
                anchor,
            ])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && stderr.contains(expected),
            "expected {expected}: {stderr}"
        );
        assert_eq!(output.stdout, [] as [u8; 0]);
        assert_eq!(fixture_git(&root, &["status", "--porcelain"]), "");
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn coordinate_proposal_refuses_blank_change_inside_raw_string_outside_target() {
    let root = fixture();
    fixture_git(&root, &["init", "--quiet"]);
    let old = concat!(
        "const DATA: &str = r#\"first\n",
        "\n",
        "last\"#;\n\n",
        "pub fn example() -> bool {\n    false\n}\n",
    );
    std::fs::write(root.join("src/lib.rs"), old).unwrap();
    fixture_git(&root, &["add", "."]);
    fixture_git(&root, &["commit", "--quiet", "-m", "base"]);
    let base = fixture_git(&root, &["rev-parse", "HEAD"]);
    let new = concat!(
        "const DATA: &str = r#\"first\n",
        "\n",
        "\n",
        "last\"#;\n\n",
        "pub fn example() -> bool {\n    false\n}\n",
    );
    std::fs::write(root.join("src/lib.rs"), new).unwrap();
    fixture_git(&root, &["add", "src/lib.rs"]);
    fixture_git(&root, &["commit", "--quiet", "-m", "raw-data-change"]);
    let candidate = fixture_git(&root, &["rev-parse", "HEAD"]);
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args([
            "assurance",
            "amend",
            "propose",
            "--base",
            &base,
            "--candidate",
            &candidate,
            "--source",
            "src/lib.rs",
            "--line",
            "6",
            "--anchor",
            "    false",
        ])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && stderr.contains("source token stream changed"),
        "raw-string data change must refuse: {stderr}"
    );
    assert_eq!(output.stdout, [] as [u8; 0]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn coordinate_proposal_accepts_inner_attributes_and_cfg_items() {
    let root = fixture();
    fixture_git(&root, &["init", "--quiet"]);
    let old = concat!(
        "#![allow(dead_code)]\n",
        "#[cfg(any())]\n",
        "fn gated() {}\n\n",
        "pub fn example() -> bool {\n    false\n}\n",
    );
    std::fs::write(root.join("src/lib.rs"), old).unwrap();
    fixture_git(&root, &["add", "."]);
    fixture_git(&root, &["commit", "--quiet", "-m", "base"]);
    let base = fixture_git(&root, &["rev-parse", "HEAD"]);
    let new = format!("\n\n{old}");
    std::fs::write(root.join("src/lib.rs"), new).unwrap();
    fixture_git(&root, &["add", "src/lib.rs"]);
    fixture_git(
        &root,
        &["commit", "--quiet", "-m", "attribute-coordinate-move"],
    );
    let candidate = fixture_git(&root, &["rev-parse", "HEAD"]);
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args([
            "assurance",
            "amend",
            "propose",
            "--base",
            &base,
            "--candidate",
            &candidate,
            "--source",
            "src/lib.rs",
            "--line",
            "6",
            "--anchor",
            "    false",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "inner-attribute token comparison refused valid move: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let proposal: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(proposal["old_line"], 6);
    assert_eq!(proposal["new_line"], 8);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn catalog_check_accepts_registered_target_without_claiming_qualification() {
    let root = fixture();
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args(["assurance", "check"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("qualification: not-established"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn new_python_target_requires_classification() {
    let root = fixture();
    std::fs::create_dir_all(root.join("verification/proof")).unwrap();
    std::fs::write(
        root.join("verification/proof/test_extra.py"),
        "# new test target\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args(["assurance", "check"])
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "new Python test target was silently unclassified"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("unclassified target"));
    std::fs::remove_dir_all(root).unwrap();
}

fn reject_catalog_change(change: impl FnOnce(&mut serde_json::Value), expected: &str) {
    let root = fixture();
    let path = root.join("verification/assurance/catalog.json");
    let mut catalog: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    change(&mut catalog);
    std::fs::write(path, serde_json::to_vec(&catalog).unwrap()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args(["assurance", "check"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && stderr.contains(expected),
        "{stderr}"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn omitted_canaries_refused_even_when_catalog_is_internally_consistent() {
    reject_catalog_change(
        |c| {
            c["profiles"]["merge"]
                .as_array_mut()
                .unwrap()
                .retain(|v| v != "canaries");
        },
        "mandatory command sequence drift",
    );
}

#[test]
fn recursive_or_unknown_commands_refused() {
    reject_catalog_change(
        |c| c["profiles"]["development"][0] = "merge".into(),
        "mandatory command sequence drift",
    );
}

#[test]
fn target_cannot_have_two_owners() {
    reject_catalog_change(
        |c| {
            let mut duplicate = c["families"][0].clone();
            duplicate["id"] = "other".into();
            c["families"].as_array_mut().unwrap().push(duplicate);
        },
        "duplicate target",
    );
}

#[test]
fn missing_authority_anchor_refused() {
    reject_catalog_change(
        |c| c["families"][0]["references"][0]["anchor"] = "AUTH-10".into(),
        "missing authority anchor",
    );
}

#[test]
fn source_area_must_cover_target() {
    reject_catalog_change(
        |c| c["families"][0]["source_areas"] = serde_json::json!(["docs"]),
        "target outside family source areas",
    );
}

#[test]
fn stale_target_refused() {
    reject_catalog_change(
        |c| {
            c["families"][0]["targets"]
                .as_array_mut()
                .unwrap()
                .push("Cargo.toml::test::missing".into());
        },
        "stale catalog targets",
    );
}

#[test]
fn duplicate_profile_keys_refused_even_with_identical_values() {
    let root = fixture();
    let path = root.join("verification/assurance/catalog.json");
    let text = std::fs::read_to_string(&path).unwrap().replace(
        "\"profiles\": {",
        "\"profiles\": {\"development\":[\"style\",\"assurance\"],",
    );
    std::fs::write(path, text).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args(["assurance", "check"])
        .output()
        .unwrap();
    assert!(!output.status.success(), "duplicate profile key accepted");
    assert!(String::from_utf8_lossy(&output.stderr).contains("duplicate"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn profile_failure_leaves_remaining_commands_unexecuted() {
    let root = fixture();
    // No justfile: the real style subprocess must fail, not be retried or
    // interpreted as evidence that later classification ran.
    let output_dir = root.with_extension("receipt");
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args(["assurance", "run", "development", "--output"])
        .arg(&output_dir)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let receipt: serde_json::Value = serde_json::from_slice(
        &std::fs::read(output_dir.join("receipt.json")).expect("failure receipt retained"),
    )
    .unwrap();
    assert_eq!(receipt["state"], "failed");
    assert_eq!(receipt["commands"][1]["state"], "unexecuted");
    assert_eq!(receipt["qualification_established"], false);
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(output_dir).unwrap();
}

#[cfg(unix)]
#[test]
fn python_discovery_refuses_symlinked_directories() {
    let root = fixture();
    std::fs::create_dir_all(root.join("verification/proof")).unwrap();
    std::os::unix::fs::symlink(root.join("src"), root.join("verification/proof/linked")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args(["assurance", "check"])
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "symlink directory silently omitted"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("symlink"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn completed_profile_is_reportable_but_incomplete_receipt_cannot_claim_pass() {
    let root = fixture();
    std::fs::write(
        root.join("justfile"),
        "fmt-check:\n    @echo fixture-style-control\n",
    )
    .unwrap();
    let output_dir = root.with_extension("receipt");
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args(["assurance", "run", "development", "--output"])
        .arg(&output_dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let path = output_dir.join("receipt.json");
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .args(["assurance", "report"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut receipt: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(receipt["state"], "passed");
    assert_eq!(receipt["qualification_established"], false);
    receipt["commands"][1]["state"] = "unexecuted".into();
    std::fs::write(&path, serde_json::to_vec(&receipt).unwrap()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .args(["assurance", "report"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("incomplete receipt claims pass"));
    let prior = std::fs::read(&path).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args(["assurance", "run", "development", "--output"])
        .arg(&output_dir)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(
        std::fs::read(path).unwrap(),
        prior,
        "existing output overwritten"
    );
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(output_dir).unwrap();
}

#[test]
fn disabling_cargo_test_does_not_hide_unclassified_code() {
    let root = fixture();
    std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    let manifest = root.join("Cargo.toml");
    let mut text = std::fs::read_to_string(&manifest).unwrap();
    text.push_str("\n[[bin]]\nname = \"untested\"\npath = \"src/main.rs\"\ntest = false\n");
    std::fs::write(manifest, text).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args(["assurance", "check"])
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "test=false hid an unclassified target"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("unclassified target"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn workflow_drift_is_detected_without_repair() {
    let root = fixture();
    let workflow = root.join(".github/workflows/ci.yml");
    let changed = std::fs::read_to_string(&workflow)
        .unwrap()
        .replace("'haq-canaries'", "'haq-inventory'");
    std::fs::write(&workflow, &changed).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .args(["assurance", "check"])
        .output()
        .unwrap();
    assert!(!output.status.success(), "omitted CI canaries accepted");
    assert!(String::from_utf8_lossy(&output.stderr).contains("workflow drift"));
    assert_eq!(std::fs::read_to_string(workflow).unwrap(), changed);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn merge_requires_independent_checkout_targets_before_execution() {
    let root = fixture();
    let output_dir = root.with_extension("receipt");
    let output = Command::new(env!("CARGO_BIN_EXE_liminal-xtask"))
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .args(["assurance", "run", "merge", "--output"])
        .arg(&output_dir)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unset CARGO_TARGET_DIR"));
    assert!(
        !output_dir.exists(),
        "execution started with incompatible global target override"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn profile_survives_atomic_replacement_of_running_tool() {
    let root = fixture();
    std::fs::create_dir(root.join("tools")).unwrap();
    let executable = root.join("tools/xtask");
    // `cp` writes the copy, not this process: a file this process held open
    // for writing could be inherited by a child another test thread forks
    // at that moment, and running it would then fail with "Text file busy"
    // (ETXTBSY) until that child execs.
    let copied = Command::new("cp")
        .arg(env!("CARGO_BIN_EXE_liminal-xtask"))
        .arg(&executable)
        .status()
        .unwrap();
    assert!(copied.success());
    std::fs::write(root.join("justfile"), "fmt-check:\n    @cp tools/xtask tools/replacement\n    @mv -f tools/replacement tools/xtask\n").unwrap();
    let output_dir = root.with_extension("receipt");
    let output = Command::new(executable)
        .current_dir(&root)
        .args(["assurance", "run", "development", "--output"])
        .arg(&output_dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let receipt: serde_json::Value =
        serde_json::from_slice(&std::fs::read(output_dir.join("receipt.json")).unwrap()).unwrap();
    assert_eq!(receipt["commands"][1]["state"], "passed");
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(output_dir).unwrap();
}

/// AM-S0.3 B1: the `tracked-sizes` guard (also the pre-push hook and the CI
/// test job) never lists or stats the locked corpus, and still checks every
/// other tracked file. In a scratch repository every tracked file is over a
/// 4-byte ceiling: one under the repository's own
/// `conformance/corpora/heldout`, and others beside it, in a sibling that only
/// shares its prefix, and in a nested copy of its path. The guard must flag
/// all of them except the corpus file.
#[test]
fn tracked_size_guard_skips_only_the_locked_corpus() {
    let scratch = liminal_scratch::ScratchDir::new("tracked-sizes").expect("scratch");
    let root = scratch.as_std_path();
    let outside = [
        "conformance/corpora/dev/big.md",
        "conformance/corpora/heldout-notes/big.md",
        "src/big.rs",
        "vendor/conformance/corpora/heldout/big.md",
    ];
    for path in outside
        .iter()
        .chain(&["conformance/corpora/heldout/v1/big.md"])
    {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "oversized\n").unwrap();
    }
    fixture_git(root, &["init", "--quiet"]);
    fixture_git(root, &["add", "."]);

    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/check_tracked_file_sizes.sh");
    let mut command = Command::new("bash");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let output = command
        .current_dir(root)
        .env("TRACKED_FILE_CEILING_BYTES", "4")
        .arg(script)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut flagged: Vec<&str> = stderr
        .lines()
        .filter_map(|line| line.strip_prefix("ERROR: tracked file "))
        .filter_map(|rest| rest.split(" is ").next())
        .collect();
    flagged.sort_unstable();
    assert!(!output.status.success(), "oversized files passed: {stderr}");
    assert_eq!(
        flagged, outside,
        "the guard must flag every oversized tracked file except the locked corpus's"
    );
}

/// A scratch git repository under `root` shaped like the conformance package
/// for `cargo doc`: conformance/Cargo.toml's real `include`, the real boundary
/// at conformance/corpora/Cargo.toml if the checkout has one, and a
/// placeholder in the repository's own conformance/corpora/heldout.
fn cargo_doc_walk_fixture(root: &std::path::Path) {
    let checkout = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let manifest: toml::Table = std::fs::read_to_string(checkout.join("conformance/Cargo.toml"))
        .unwrap()
        .parse()
        .unwrap();
    let boundary = std::fs::read_to_string(checkout.join("conformance/corpora/Cargo.toml")).ok();
    let mut package = toml::Table::new();
    for (key, value) in [
        ("name", "conformance-fixture"),
        ("version", "0.0.0"),
        ("edition", "2024"),
    ] {
        package.insert(key.into(), value.into());
    }
    if let Some(include) = manifest["package"].get("include") {
        package.insert("include".into(), include.clone());
    }
    let package = toml::to_string(&toml::Table::from_iter([(
        "package".to_owned(),
        toml::Value::Table(package),
    )]))
    .unwrap();
    let mut files = vec![
        (
            "Cargo.toml",
            "[workspace]\nresolver = \"3\"\nmembers = [\"conformance\"]\n".to_owned(),
        ),
        ("conformance/Cargo.toml", package),
        ("conformance/src/lib.rs", "//! Fixture.\n".to_owned()),
        ("conformance/README.md", "fixture\n".to_owned()),
        (
            "conformance/corpora/heldout/v1/placeholder.md",
            "fixture\n".to_owned(),
        ),
    ];
    if let Some(boundary) = boundary {
        assert!(
            boundary.parse::<toml::Table>().unwrap().is_empty(),
            "the boundary must be neither a package nor a workspace"
        );
        files.push(("conformance/corpora/Cargo.toml", boundary));
    }
    for (path, text) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    fixture_git(root, &["init", "--quiet"]);
    fixture_git(root, &["add", "."]);
}

/// `cargo doc` of the fixture package into `target`: whether it built,
/// whether rustdoc ran, and cargo's stderr.
fn fixture_cargo_doc(root: &std::path::Path, target: &std::path::Path) -> (bool, bool, String) {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    for (key, _) in std::env::vars_os() {
        let key_text = key.to_string_lossy();
        if key_text.starts_with("GIT_")
            || key_text.contains("RUSTFLAGS")
            || key_text.contains("RUSTDOCFLAGS")
        {
            command.env_remove(key);
        }
    }
    let output = command
        .current_dir(root)
        .args(["doc", "--offline", "--no-deps", "-p", "conformance-fixture"])
        .env("CARGO_TARGET_DIR", target)
        .env("CARGO_BUILD_BUILD_DIR", target)
        .env("CARGO_TERM_COLOR", "never")
        .env("RUSTC_WRAPPER", "")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    (
        output.status.success(),
        stderr.contains("Documenting conformance-fixture"),
        stderr,
    )
}

/// AM-S0.3 B3: the merge gate's `cargo doc` lists liminal-conformance's files
/// for the package's fingerprint, and that listing never opens
/// conformance/corpora/heldout (00-protocol §5.14; ADR-0023 item 10). Without
/// `include`, cargo lists a package in a git work tree with git's dirwalk,
/// which opens every directory under the package, sub-packages' included, and
/// only then drops their files. With `include`, cargo walks the tree itself
/// and does not descend into a directory holding a Cargo.toml.
///
/// The fixture repository takes the real `include` and boundary. Its corpus
/// also holds a directory no one may read: a dirwalk that opens the corpus
/// fails the doc build, and a walk that lists the placeholder re-runs rustdoc
/// once the placeholder is newer. A newer README must still re-run it, so the
/// listing still covers the rest of the package.
#[test]
#[cfg(unix)]
fn cargo_doc_never_lists_the_locked_corpus() {
    use std::os::unix::fs::PermissionsExt as _;

    let scratch = liminal_scratch::ScratchDir::new("cargo-doc-walk").expect("scratch");
    let root = scratch.as_std_path().join("repo");
    let target = scratch.as_std_path().join("target");
    cargo_doc_walk_fixture(&root);
    let sealed = root.join("conformance/corpora/heldout/sealed");
    std::fs::create_dir(&sealed).unwrap();
    std::fs::set_permissions(&sealed, std::fs::Permissions::from_mode(0o000)).unwrap();
    let newer = |path: &str, hours: u64| {
        let time = std::time::SystemTime::now() + std::time::Duration::from_secs(hours * 3600);
        std::fs::File::options()
            .write(true)
            .open(root.join(path))
            .unwrap()
            .set_modified(time)
            .unwrap();
    };
    let blind = std::fs::read_dir(&sealed).is_ok();
    let first = fixture_cargo_doc(&root, &target);
    newer("conformance/corpora/heldout/v1/placeholder.md", 1);
    let corpus = fixture_cargo_doc(&root, &target);
    newer("conformance/README.md", 2);
    let readme = fixture_cargo_doc(&root, &target);
    std::fs::set_permissions(&sealed, std::fs::Permissions::from_mode(0o755)).unwrap();

    assert!(
        !blind,
        "the sealed directory is readable here, so a walk into it cannot fail"
    );
    assert_eq!(
        [
            (first.0, first.1),
            (corpus.0, corpus.1),
            (readme.0, readme.1)
        ],
        [(true, true), (true, false), (true, true)],
        "(doc built, rustdoc ran) for the first doc build, after a newer corpus \
         placeholder, and after a newer README: the listing entered the locked corpus, \
         or stopped covering the package\n--- first:\n{}\n--- corpus:\n{}\n--- readme:\n{}",
        first.2,
        corpus.2,
        readme.2
    );
}

/// The only place a trace archive may be tracked: the frozen fuzz access
/// evidence. The trailing slash keeps a sibling such as `access-notes/` out.
const TRACE_ARCHIVE_HOME: &str = "conformance/haqp/evidence/access/";

/// The most bytes one read hands the archive scan.
const TRACE_SCAN_READ: usize = 1 << 22;

/// The compression suffixes a trace archive's name may carry, one at most. The
/// scan decodes the zstd ones and refuses the rest.
const TRACE_COMPRESSION_SUFFIXES: [&str; 6] = [".zst", ".zstd", ".gz", ".xz", ".bz2", ".lz4"];

/// The index mode of a symbolic link, as `git ls-files -s` prints it.
const SYMLINK_MODE: &str = "120000";

/// The allowed archives the guard need not scan again, by path and the blob id
/// the index held when they were scanned. The guard skips an archive pinned
/// here at the blob the index holds now and scans every other allowed archive
/// in full, from the blob the index holds, so a pin and a scan vouch for the
/// same bytes; `every_pinned_access_archive_is_in_the_index_at_its_blob` fails
/// when a pin no longer matches the index. To re-pin, drop the pin, let the
/// guard scan the archive in full, and pin its blob again only if it passes.
const SCANNED_CLEAN_ACCESS_ARCHIVES: &[(&str, &str)] = &[
    // scanned clean under the token rule on 2026-10-30, in this commit's red/green runs
    (
        "conformance/haqp/evidence/access/canonical_round_trip.trace.zst",
        "29c0bfd713657e89380e4b2704345bb5b61ce0fc",
    ),
    (
        "conformance/haqp/evidence/access/cst_parse.trace.zst",
        "cb4afc6b3c9150df9bc256d642213a4edbc02b87",
    ),
    (
        "conformance/haqp/evidence/access/format_idempotent.trace.zst",
        "b93735948efd15aad6d273bd0731eb8375b37e4d",
    ),
    (
        "conformance/haqp/evidence/access/graph_interchange_codec.trace.zst",
        "9f3a0e581c75096ae4dea05eb968a6197e4be494",
    ),
    (
        "conformance/haqp/evidence/access/html_render.trace.zst",
        "dc5569a96d5b0bc1dc9a06700b8ab7ea42a469ee",
    ),
    (
        "conformance/haqp/evidence/access/ilrp_recovery.trace.zst",
        "d5021c77125982bd0539824ec5de6ce1eebcb91e",
    ),
    (
        "conformance/haqp/evidence/access/incremental_full_equivalence.trace.zst",
        "4754d591c9b93fbae2247b55be8d12b48c9004cf",
    ),
];

/// How the trace-archive guard sees one tracked path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TraceArchive {
    /// Not a trace archive.
    No,
    /// A trace archive under [`TRACE_ARCHIVE_HOME`].
    Allowed,
    /// A trace archive anywhere else.
    Misplaced,
}

/// A trace archive is a file whose name, in any ASCII case, once at most one
/// compression suffix and then at most one all-digit `.<pid>` suffix (as
/// `strace -ff` writes) are stripped, ends in `.trace` or `.strace`, or starts
/// with `strace` and has the extension `.log`, `.txt` or `.out`. So
/// `strace.log.12345.zst` is one. A labeled `.trace.ndjson` fixture is not.
fn classify_trace_archive(path: &str) -> TraceArchive {
    let name = path
        .rsplit_once('/')
        .map_or(path, |(_, name)| name)
        .to_ascii_lowercase();
    let unpacked = TRACE_COMPRESSION_SUFFIXES
        .iter()
        .find_map(|&suffix| name.strip_suffix(suffix))
        .unwrap_or(&name);
    let traced = unpacked
        .rsplit_once('.')
        .filter(|(_, pid)| !pid.is_empty() && pid.bytes().all(|byte| byte.is_ascii_digit()))
        .map_or(unpacked, |(stem, _)| stem);
    let strace_log = traced.starts_with("strace")
        && traced
            .rsplit_once('.')
            .is_some_and(|(_, extension)| matches!(extension, "log" | "txt" | "out"));
    let archive = [".trace", ".strace"]
        .iter()
        .any(|&suffix| traced.ends_with(suffix));
    if !(archive || strace_log) {
        TraceArchive::No
    } else if path.starts_with(TRACE_ARCHIVE_HOME) {
        TraceArchive::Allowed
    } else {
        TraceArchive::Misplaced
    }
}

/// How the guard sees one index entry: as [`classify_trace_archive`] sees its
/// path, except that an allowed archive whose index mode is [`SYMLINK_MODE`]
/// is refused as misplaced. A symbolic link's blob is only its target, and the
/// bytes it stands for lie wherever that points, so the guard never opens it.
fn classify_trace_archive_entry(path: &str, mode: &str) -> TraceArchive {
    match classify_trace_archive(path) {
        TraceArchive::Allowed if mode == SYMLINK_MODE => TraceArchive::Misplaced,
        verdict => verdict,
    }
}

/// Whether the scan zstd-decodes an archive named `path`: yes when the name
/// ends in `.zst` or `.zstd`, in any ASCII case, and no when it carries no
/// compression suffix. The scan has no decoder for the other suffixes, so an
/// archive under one fails the guard, before anything is opened, instead of
/// passing on compressed bytes.
fn trace_archive_is_zstd(path: &std::path::Path) -> bool {
    let name = path.to_string_lossy().to_ascii_lowercase();
    let compression = TRACE_COMPRESSION_SUFFIXES
        .into_iter()
        .find(|suffix| name.ends_with(suffix));
    if let Some(suffix) = compression.filter(|suffix| !matches!(*suffix, ".zst" | ".zstd")) {
        panic!(
            "{}: the scan cannot decode a {suffix} archive, so it cannot show that the \
             archive does not name the locked corpus",
            path.display()
        );
    }
    compression.is_some()
}

/// The bytes the scan reads from the archive named `path`, given its stored
/// bytes: zstd-decoded when `zstd_coded`, as they are otherwise.
fn trace_archive_decoder(
    path: &std::path::Path,
    zstd_coded: bool,
    stored: impl std::io::Read + 'static,
) -> Box<dyn std::io::Read> {
    if zstd_coded {
        Box::new(
            zstd::stream::read::Decoder::new(stored)
                .unwrap_or_else(|error| panic!("{}: not zstd: {error}", path.display())),
        )
    } else {
        Box::new(stored)
    }
}

/// Opens one archive file for the scan, decoded as [`trace_archive_is_zstd`]
/// decides. The guard reads index blobs instead
/// ([`locked_corpus_mentions_in_blob`]); the scan's own tests read scratch
/// files through this.
fn trace_archive_reader(path: &std::path::Path) -> Box<dyn std::io::Read> {
    let zstd_coded = trace_archive_is_zstd(path);
    let file = std::fs::File::open(path)
        .unwrap_or_else(|error| panic!("{}: cannot open: {error}", path.display()));
    trace_archive_decoder(path, zstd_coded, file)
}

/// How often one archive names the locked corpus: [`locked_corpus_tokens`] at
/// the production read size, on the bytes [`trace_archive_reader`] yields.
fn locked_corpus_mentions(path: &std::path::Path) -> usize {
    locked_corpus_tokens(trace_archive_reader(path), TRACE_SCAN_READ, path)
}

/// How often the allowed archive `path` names the locked corpus in the blob
/// `blob` of the repository at `root`: [`locked_corpus_tokens`] at the
/// production read size, on the bytes `git cat-file blob` streams, decoded as
/// the archive's name says. The guard's pins name index blobs, so its scan
/// reads them too and never the work tree: a pin and a scan vouch for the same
/// bytes. A failed `git cat-file` fails the guard instead of counting nothing.
fn locked_corpus_mentions_in_blob(root: &std::path::Path, path: &str, blob: &str) -> usize {
    let label = std::path::Path::new(path);
    let zstd_coded = trace_archive_is_zstd(label);
    let mut cat_file = git_at(root)
        .args(["cat-file", "blob", blob])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("{path}: cannot run git cat-file: {error}"));
    let stored = cat_file
        .stdout
        .take()
        .expect("git cat-file's stdout is piped");
    // The scan reads the stream to its end, so git is not left blocked on a
    // full pipe when it is waited for.
    let mentions = locked_corpus_tokens(
        trace_archive_decoder(label, zstd_coded, stored),
        TRACE_SCAN_READ,
        label,
    );
    let finished = cat_file
        .wait_with_output()
        .unwrap_or_else(|error| panic!("{path}: git cat-file did not finish: {error}"));
    assert!(
        finished.status.success(),
        "{path}: git cat-file blob {blob} failed: {}",
        String::from_utf8_lossy(&finished.stderr)
    );
    mentions
}

/// How often a stream names the locked corpus: each occurrence of the token
/// `heldout`, in any ASCII case, with no `[A-Za-z0-9_-]` byte on either side,
/// the start and the end of the stream counting as boundaries. That covers a
/// bare component, `/heldout/` and a trailing `heldout/` in strace output, and
/// not `heldout_manifest_locked` or `heldout-notes`. Each read is handed a
/// buffer of `read_size` bytes; `path` only labels a read error. The bytes are
/// streamed through a window and are never kept or printed.
///
/// The candidates are the `h` and `H` bytes in the UTF-8 runs of the window
/// (an ASCII token never crosses an invalid byte), found by the standard
/// library's byte search rather than a loop compiled in this unoptimized
/// test crate.
fn locked_corpus_tokens(
    mut reader: impl std::io::Read,
    read_size: usize,
    path: &std::path::Path,
) -> usize {
    const TOKEN: &str = "heldout";
    assert!(read_size > 0, "the scan reads at least one byte at a time");
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-';
    // A token that ends the window waits for the next read to show the byte
    // after it, so it is carried over with the byte before it. A token that
    // ends before the carried bytes do was decided in an earlier window.
    let carry = TOKEN.len() + 1;
    let mut window = Vec::with_capacity(carry + read_size);
    let mut chunk = vec![0; read_size];
    let mut at_stream_start = true;
    let mut mentions = 0;
    loop {
        let read = match reader.read(&mut chunk) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => panic!("{}: cannot read: {error}", path.display()),
        };
        let at_stream_end = read == 0;
        let carried = window.len();
        window.extend_from_slice(&chunk[..read]);
        let mut offset = 0;
        for run in window.utf8_chunks() {
            for first in ['h', 'H'] {
                for (at, _) in run.valid().match_indices(first) {
                    let start = offset + at;
                    let end = start + TOKEN.len();
                    if end < carried
                        || !window
                            .get(start..end)
                            .is_some_and(|bytes| bytes.eq_ignore_ascii_case(TOKEN.as_bytes()))
                    {
                        continue;
                    }
                    let bounded_before = start
                        .checked_sub(1)
                        .map_or(at_stream_start, |before| !word(window[before]));
                    let bounded_after =
                        window.get(end).map_or(at_stream_end, |&after| !word(after));
                    if bounded_before && bounded_after {
                        mentions += 1;
                    }
                }
            }
            offset += run.valid().len() + run.invalid().len();
        }
        if at_stream_end {
            break;
        }
        let drained = window.len().saturating_sub(carry);
        window.drain(..drained);
        at_stream_start &= drained == 0;
    }
    mentions
}

/// The blob id the index holds for each stage-0 entry under
/// [`TRACE_ARCHIVE_HOME`], from `git ls-files -s`: the index only, and nothing
/// under conformance/corpora.
fn access_archive_blobs(root: &std::path::Path) -> std::collections::BTreeMap<String, String> {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let output = command
        .current_dir(root)
        .args([
            "ls-files",
            "-s",
            "-z",
            "--",
            TRACE_ARCHIVE_HOME.trim_end_matches('/'),
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
        .stdout
        .split(|&byte| byte == 0)
        .filter_map(|entry| {
            let entry = String::from_utf8_lossy(entry);
            let (status, path) = entry.split_once('\t')?;
            let mut fields = status.split(' ');
            let (_mode, blob, stage) = (fields.next()?, fields.next()?, fields.next()?);
            (stage == "0").then(|| (path.to_owned(), blob.to_owned()))
        })
        .collect()
}

/// Whether an allowed archive is pinned in [`SCANNED_CLEAN_ACCESS_ARCHIVES`]
/// at the blob the index holds for it now.
fn pinned_clean(path: &str, index_blobs: &std::collections::BTreeMap<String, String>) -> bool {
    SCANNED_CLEAN_ACCESS_ARCHIVES.iter().any(|&(pinned, blob)| {
        pinned == path && index_blobs.get(path).is_some_and(|held| held == blob)
    })
}

/// `git` at `root` with no inherited `GIT_*` variable, so that it reads the
/// repository there and no other.
fn git_at(root: &std::path::Path) -> Command {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    command.current_dir(root);
    command
}

/// What the trace-archive guard finds in the index of the repository at
/// `root`: the archives it refuses (tracked outside [`TRACE_ARCHIVE_HOME`], or
/// a symbolic link there), and the allowed archives whose index blob names
/// the locked corpus, with their match counts. The listing reads the index
/// only, with the corpus excluded, and gives each entry's mode and blob. An
/// allowed archive pinned in [`SCANNED_CLEAN_ACCESS_ARCHIVES`] at the blob the
/// index holds was scanned clean when it was pinned and is skipped; any other
/// is scanned in full from its index blob, and stderr says so.
fn trace_archive_findings(root: &std::path::Path) -> (Vec<String>, Vec<(String, usize)>) {
    let output = git_at(root)
        .args([
            "ls-files",
            "-s",
            "-z",
            "--",
            ":(top,exclude)conformance/corpora/heldout",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let index_blobs = access_archive_blobs(root);
    let mut misplaced = Vec::new();
    let mut naming_the_corpus = Vec::new();
    for entry in output.stdout.split(|&byte| byte == 0) {
        if entry.is_empty() {
            continue;
        }
        let entry = String::from_utf8_lossy(entry);
        let (status, path) = entry
            .split_once('\t')
            .unwrap_or_else(|| panic!("not a `git ls-files -s` entry: {entry:?}"));
        let mut fields = status.split(' ');
        let (Some(mode), Some(blob)) = (fields.next(), fields.next()) else {
            panic!("not a `git ls-files -s` entry: {entry:?}");
        };
        match classify_trace_archive_entry(path, mode) {
            TraceArchive::No => {}
            TraceArchive::Misplaced => misplaced.push(path.to_owned()),
            TraceArchive::Allowed if pinned_clean(path, &index_blobs) => {}
            TraceArchive::Allowed => {
                let mentions = locked_corpus_mentions_in_blob(root, path, blob);
                eprintln!(
                    "{path}: not pinned at its index blob; scanned in full, {mentions} mentions"
                );
                if mentions > 0 {
                    naming_the_corpus.push((path.to_owned(), mentions));
                }
            }
        }
    }
    (misplaced, naming_the_corpus)
}

/// AM-S0.3 B20 (ADR-0023 item 10, ADR-0028): no trace archive is tracked
/// outside the frozen fuzz access evidence. An strace of a run that walked
/// `conformance/corpora/heldout/` records its entry names and sizes, so an
/// archive anywhere else is a copy of them outside the closed list of readers;
/// the review lanes in docs/execution/reviews held five until S0 removed them.
/// A symbolic link there is refused too: the bytes it stands for lie wherever
/// it points. The archives that stay must not name the locked corpus either;
/// [`trace_archive_findings`] says which are scanned, and they are read from
/// the index. A failure names paths and match counts, never content.
#[test]
fn no_trace_archive_is_tracked_outside_the_frozen_access_evidence() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (misplaced, naming_the_corpus) = trace_archive_findings(&root);
    assert_eq!(
        (misplaced, naming_the_corpus),
        (Vec::<String>::new(), Vec::<(String, usize)>::new()),
        "(trace archives tracked outside {TRACE_ARCHIVE_HOME}, archives there that name \
         the locked corpus with their match counts)"
    );
}

/// The classifier behind the trace-archive guard: which file names are
/// archives, and that only the access evidence directory itself, trailing
/// slash included, may hold them.
#[test]
fn trace_archives_are_allowed_only_in_the_frozen_access_evidence() {
    let flagged = [
        "docs/x/a.trace",
        "docs/x/a.TRACE.zst",
        "scripts/x.strace",
        "conformance/haqp/evidence/access-notes/x.trace",
    ];
    let allowed = ["conformance/haqp/evidence/access/x.trace.zst"];
    let not_archives = [
        "conformance/fixtures/traces/labeled/x.trace.ndjson",
        "docs/x/a.trace.json",
    ];
    let expected: Vec<(&str, TraceArchive)> = flagged
        .iter()
        .map(|&path| (path, TraceArchive::Misplaced))
        .chain(allowed.iter().map(|&path| (path, TraceArchive::Allowed)))
        .chain(not_archives.iter().map(|&path| (path, TraceArchive::No)))
        .collect();
    let classified: Vec<(&str, TraceArchive)> = expected
        .iter()
        .map(|&(path, _)| (path, classify_trace_archive(path)))
        .collect();
    assert_eq!(classified, expected);
}

/// The archive scan behind the guard at its production read size, in a plain
/// archive and a zstd one: it counts a token that straddles the first 4 MiB
/// read, one beside bytes that are not UTF-8 and a bare one, and no near miss.
#[test]
fn the_trace_archive_scan_counts_every_mention_of_the_locked_corpus() {
    let scratch = liminal_scratch::ScratchDir::new("trace-archive-scan").expect("scratch");
    let mut bytes = vec![b'.'; TRACE_SCAN_READ - 10];
    // One mention across the first read's end, one between invalid bytes and,
    // in the second line, one bare token among the near misses.
    bytes.extend_from_slice(b"corpora/heldout/v1 \xff heldout/ \xc3");
    bytes.extend_from_slice(b" held out heldout corpora/ heldout-notes corpora/held");
    let plain = scratch.as_std_path().join("a.trace");
    let compressed = scratch.as_std_path().join("a.TRACE.ZST");
    std::fs::write(&plain, &bytes).unwrap();
    std::fs::write(&compressed, zstd::encode_all(&bytes[..], 0).unwrap()).unwrap();
    assert_eq!(
        [
            locked_corpus_mentions(&plain),
            locked_corpus_mentions(&compressed)
        ],
        [3, 3]
    );
}

/// The classifier's wider names: one compression suffix, then one strace `-ff`
/// pid suffix, is stripped before `.trace` or `.strace` is looked for, and an
/// `strace*` file with the extension `.log`, `.txt` or `.out` is an archive too.
#[test]
fn trace_archive_names_cover_compression_pid_suffixes_and_strace_logs() {
    let flagged = [
        "docs/x/a.strace.zst",
        "docs/x/reviews.trace.12345",
        "docs/x/a.trace.12345.zst",
        "docs/x/a.trace.gz",
        "docs/x/a.trace.xz",
        "docs/x/a.trace.bz2",
        "docs/x/a.trace.lz4",
        "docs/x/a.Trace.ZSTD",
        "docs/x/strace.log",
        "docs/x/strace-out.txt",
        "docs/x/STRACE.out",
    ];
    let allowed = [
        "conformance/haqp/evidence/access/x.strace.zst",
        "conformance/haqp/evidence/access/x.trace.12345",
        "conformance/haqp/evidence/access/strace.log",
    ];
    let not_archives = [
        "docs/x/a.trace.ndjson",
        "docs/x/a.trace.json",
        "docs/x/notes-strace.md",
        "docs/x/a.trace.12a45",
        "conformance/haqp/evidence/access/strace.version",
    ];
    let expected: Vec<(&str, TraceArchive)> = flagged
        .iter()
        .map(|&path| (path, TraceArchive::Misplaced))
        .chain(allowed.iter().map(|&path| (path, TraceArchive::Allowed)))
        .chain(not_archives.iter().map(|&path| (path, TraceArchive::No)))
        .collect();
    let classified: Vec<(&str, TraceArchive)> = expected
        .iter()
        .map(|&(path, _)| (path, classify_trace_archive(path)))
        .collect();
    assert_eq!(classified, expected);
}

/// The token rule on its own, in memory: a mention of the locked corpus is the
/// token in any ASCII case with no `[A-Za-z0-9_-]` byte beside it, the start
/// and end of the stream counting as boundaries.
#[test]
fn the_trace_archive_scan_counts_the_locked_corpus_as_a_token() {
    let cases: &[(&[u8], usize)] = &[
        (b"openat(5, \"heldout\", O_RDONLY)", 1),
        (b"heldout", 1),
        (b"/heldout/", 1),
        (b"heldout/", 1),
        (b"corpora/heldout/v1", 1),
        (b"HeldOut", 1),
        (b"\xffheldout\xfe", 1),
        (b"heldout heldout", 2),
        (b"heldout_manifest_locked", 0),
        (b"heldout-notes", 0),
        (b"xheldout", 0),
        (b"heldout9", 0),
        (b"-heldout", 0),
        (b"held out", 0),
        (b"heldou", 0),
    ];
    let label = std::path::Path::new("in-memory");
    let expected: Vec<(String, usize)> = cases
        .iter()
        .map(|&(bytes, count)| (String::from_utf8_lossy(bytes).into_owned(), count))
        .collect();
    let counted: Vec<(String, usize)> = cases
        .iter()
        .map(|&(bytes, _)| {
            (
                String::from_utf8_lossy(bytes).into_owned(),
                locked_corpus_tokens(bytes, TRACE_SCAN_READ, label),
            )
        })
        .collect();
    assert_eq!(counted, expected);
}

/// Hands the scan exactly `size` bytes per read until the stream runs out,
/// however `inner` delivers them, and records each read's length.
struct ExactReads<R> {
    inner: R,
    size: usize,
    reads: Vec<usize>,
}

impl<R: std::io::Read> std::io::Read for ExactReads<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let want = self.size.min(buffer.len());
        let mut filled = 0;
        while filled < want {
            match self.inner.read(&mut buffer[filled..want]) {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        self.reads.push(filled);
        Ok(filled)
    }
}

/// The scan at small read sizes, on a scratch archive in plain, `.zst` and
/// `.zstd` form, behind a reader that hands it exactly the read size each
/// time: at every size from 1 to 16 the read boundaries fall inside the
/// mentions by construction, and every count is pinned.
#[test]
fn the_trace_archive_scan_finds_the_token_across_read_boundaries() {
    let scratch = liminal_scratch::ScratchDir::new("trace-archive-boundaries").expect("scratch");
    // Seven mentions: at the start of the stream, in capitals between slashes,
    // quoted in an openat line, twice in one path, between bytes that are not
    // UTF-8, and at the end of the stream; eight near misses between them.
    let bytes: &[u8] = b"heldout/v1 /HELDOUT/ openat(5, \"heldout\", O_RDONLY) \
        heldout_manifest_locked heldout-notes xheldout heldout9 -heldout _heldout \
        held out heldou /heldout/heldout/ \xffHeldOut\xfe heldout";
    let plain = scratch.as_std_path().join("a.trace");
    let zst = scratch.as_std_path().join("a.trace.zst");
    let per_pid = scratch.as_std_path().join("a.strace.12345.ZSTD");
    std::fs::write(&plain, bytes).unwrap();
    std::fs::write(&zst, zstd::encode_all(bytes, 0).unwrap()).unwrap();
    std::fs::write(&per_pid, zstd::encode_all(bytes, 3).unwrap()).unwrap();
    let mut expected = Vec::new();
    let mut counted = Vec::new();
    for path in [&plain, &zst, &per_pid] {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        for size in 1..=16 {
            let mut boundaries = vec![size; bytes.len() / size];
            if !bytes.len().is_multiple_of(size) {
                boundaries.push(bytes.len() % size);
            }
            boundaries.push(0);
            let mut exact = ExactReads {
                inner: trace_archive_reader(path),
                size,
                reads: Vec::new(),
            };
            let mentions = locked_corpus_tokens(&mut exact, size, path);
            expected.push((name.clone(), size, 7, true));
            counted.push((name.clone(), size, mentions, exact.reads == boundaries));
        }
    }
    assert_eq!(
        counted, expected,
        "(archive, read size, mentions, reads exactly that size)"
    );
}

/// An allowed archive under a compression the scan cannot decode fails the
/// guard instead of passing on its compressed bytes.
#[test]
#[should_panic(expected = "the scan cannot decode a .gz archive")]
fn the_trace_archive_scan_refuses_a_compression_it_cannot_decode() {
    // Unretained: this test passes by panicking, and its scratch must not stay.
    let scratch = liminal_scratch::ScratchDir::new_unretained("trace-archive-gz").expect("scratch");
    let path = scratch.as_std_path().join("a.trace.gz");
    std::fs::write(&path, b"not scanned").unwrap();
    locked_corpus_mentions(&path);
}

/// A pin in [`SCANNED_CLEAN_ACCESS_ARCHIVES`] vouches for one blob. Once the
/// index no longer holds its path at that blob, the guard scans the archive in
/// full again, and this test fails until the pin is renewed or dropped, so a
/// stale pin cannot rot unseen.
#[test]
fn every_pinned_access_archive_is_in_the_index_at_its_blob() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let index_blobs = access_archive_blobs(&root);
    let stale: Vec<(&str, &str, Option<&str>)> = SCANNED_CLEAN_ACCESS_ARCHIVES
        .iter()
        .map(|&(path, blob)| (path, blob, index_blobs.get(path).map(String::as_str)))
        .filter(|&(_, blob, held)| held != Some(blob))
        .collect();
    assert!(
        stale.is_empty(),
        "stale pins in SCANNED_CLEAN_ACCESS_ARCHIVES (path, pinned blob, index blob): \
         {stale:?}. Re-scan and re-pin each: drop its pin, run \
         no_trace_archive_is_tracked_outside_the_frozen_access_evidence, which then scans \
         it in full, and pin the blob the index holds only if that passes; drop the pin \
         of an archive that left the index"
    );
}

/// The `strace*` clause strips suffixes as the `.trace` clause does: at most
/// one compression suffix, then at most one all-digit `.<pid>` suffix, before
/// it reads the extension. So `strace -ff -o strace.log` output, a compressed
/// log, and the two together are archives.
#[test]
fn strace_logs_are_archives_under_a_compression_and_a_pid_suffix() {
    let flagged = [
        "docs/x/strace.log.12345",
        "docs/x/strace.log.gz",
        "docs/x/strace.log.12345.zst",
        "docs/x/STRACE.out.12345.XZ",
        "docs/x/strace-run.txt.zstd",
    ];
    let allowed = [
        "conformance/haqp/evidence/access/strace.log.12345",
        "conformance/haqp/evidence/access/strace.log.12345.zst",
    ];
    let not_archives = [
        "docs/x/strace.log.12a45",
        "docs/x/strace.log.12345.67890",
        "docs/x/strace.log.gz.zst",
        "conformance/haqp/evidence/access/strace.version.gz",
    ];
    let expected: Vec<(&str, TraceArchive)> = flagged
        .iter()
        .map(|&path| (path, TraceArchive::Misplaced))
        .chain(allowed.iter().map(|&path| (path, TraceArchive::Allowed)))
        .chain(not_archives.iter().map(|&path| (path, TraceArchive::No)))
        .collect();
    let classified: Vec<(&str, TraceArchive)> = expected
        .iter()
        .map(|&(path, _)| (path, classify_trace_archive(path)))
        .collect();
    assert_eq!(classified, expected, "(path, verdict)");
}

/// An index entry's mode joins its name in the guard's verdict: an allowed
/// archive whose mode is `120000`, a symbolic link, is refused as misplaced
/// and so is never opened. Other modes, and a path that is not an allowed
/// archive, keep the verdict its name gives.
#[test]
fn an_allowed_trace_archive_that_is_a_symbolic_link_is_refused() {
    let cases = [
        (
            "conformance/haqp/evidence/access/x.trace.zst",
            "100644",
            TraceArchive::Allowed,
        ),
        (
            "conformance/haqp/evidence/access/x.trace.zst",
            "100755",
            TraceArchive::Allowed,
        ),
        (
            "conformance/haqp/evidence/access/x.trace.zst",
            "120000",
            TraceArchive::Misplaced,
        ),
        (
            "conformance/haqp/evidence/access/strace.log.12345",
            "120000",
            TraceArchive::Misplaced,
        ),
        ("docs/x/a.trace", "100644", TraceArchive::Misplaced),
        ("docs/x/a.trace", "120000", TraceArchive::Misplaced),
        (
            "conformance/haqp/evidence/access/strace.version",
            "120000",
            TraceArchive::No,
        ),
    ];
    let classified: Vec<(&str, &str, TraceArchive)> = cases
        .iter()
        .map(|&(path, mode, _)| (path, mode, classify_trace_archive_entry(path, mode)))
        .collect();
    assert_eq!(classified, cases, "(path, index mode, verdict)");
}

/// The guard end to end on a scratch repository whose index and work tree
/// disagree: it scans each allowed archive's index blob, never the work tree,
/// and refuses a symbolic link under [`TRACE_ARCHIVE_HOME`] without reading
/// it. `staged.trace.zst` names the locked corpus in its staged blob only and
/// `unstaged.trace` in its work-tree file only. `link.trace` is a symbolic
/// link in the index, whose target names the corpus, over a clean regular
/// file in the work tree.
#[test]
fn the_trace_archive_guard_reads_index_blobs_and_refuses_archive_symlinks() {
    let scratch = liminal_scratch::ScratchDir::new("trace-archive-index").expect("scratch");
    let root = scratch.as_std_path().join("repo");
    let home = root.join(TRACE_ARCHIVE_HOME);
    std::fs::create_dir_all(&home).unwrap();
    let git = |args: &[&str]| {
        let output = git_at(&root).args(args).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    let naming = b"openat(AT_FDCWD, \"conformance/corpora/heldout/v1\", O_RDONLY) = 3\n";
    let clean = b"openat(AT_FDCWD, \"src/lib.rs\", O_RDONLY) = 3\n";
    let zstd_of = |bytes: &[u8]| zstd::encode_all(bytes, 0).unwrap();
    let staged = home.join("staged.trace.zst");
    let unstaged = home.join("unstaged.trace");
    git(&["-c", "init.templateDir=", "init", "--quiet"]);
    std::fs::write(&staged, zstd_of(naming)).unwrap();
    std::fs::write(&unstaged, clean).unwrap();
    git(&["add", "--", TRACE_ARCHIVE_HOME]);
    std::fs::write(&staged, zstd_of(clean)).unwrap();
    std::fs::write(&unstaged, naming).unwrap();
    let target = scratch.as_std_path().join("link-target");
    std::fs::write(
        &target,
        "../../../../conformance/corpora/heldout/v1/a.trace",
    )
    .unwrap();
    let link_blob = git(&[
        "hash-object",
        "-w",
        "--no-filters",
        "--",
        &target.to_string_lossy(),
    ]);
    let link = format!("{TRACE_ARCHIVE_HOME}link.trace");
    git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("{SYMLINK_MODE},{link_blob},{link}"),
    ]);
    std::fs::write(root.join(&link), clean).unwrap();
    assert_eq!(
        trace_archive_findings(&root),
        (
            vec![link],
            vec![(format!("{TRACE_ARCHIVE_HOME}staged.trace.zst"), 1)]
        ),
        "(refused archives, allowed archives whose index blob names the locked corpus): \
         the guard read the work tree, or read or accepted a symbolic link"
    );
}
