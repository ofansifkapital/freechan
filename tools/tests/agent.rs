//! Works with the programs of OpenSSH, on throwaway keys in agents of their own.

use freechan_client::{certificate_text, name};
use freechan_common::ssh::envelope;
use freechan_common::Admin;
use freechan_tools::{agent::*, testing::*, *};
use std::process::{Child, Command, Stdio};
use std::{fs, io::Write, path::PathBuf, time::Duration};

/// A folder with a key in an agent, which ends with the test.
struct Vault {
    folder: PathBuf,
    agent: Child,
}

impl Vault {
    fn new(test: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("freechan-{test}-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let socket = folder.join("page.agent");
        let mut agent = Command::new("ssh-agent");
        let agent = agent.args(["-D", "-a"]).arg(&socket);
        let agent = agent.stdout(Stdio::null()).spawn().unwrap();
        let vault = Self { folder, agent };
        for _ in 0..100 {
            if socket.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        vault.run(
            "ssh-keygen",
            &["-q", "-t", "ed25519", "-N", "", "-C", "", "-f", "page"],
            "",
        );
        vault.run("ssh-add", &["-q", "page"], "");
        vault
    }

    /// Fails when the program fails.
    fn run(&self, program: &str, args: &[&str], input: &str) -> String {
        let mut run = Command::new(program);
        run.args(args)
            .current_dir(&self.folder)
            .env("SSH_AUTH_SOCK", "page.agent");
        let run = run
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut run = run.spawn().unwrap();
        run.stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let done = run.wait_with_output().unwrap();
        let said = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{program} {args:?}: {said}");
        String::from_utf8(done.stdout).unwrap()
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        fs::write(self.folder.join(name), text).unwrap();
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = self.agent.kill();
        let _ = self.agent.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn an_agent_signs_what_openssh_accepts() {
    let vault = Vault::new("agent");
    let agent = Agent::open(&vault.folder, "page").unwrap();
    // The record of an admin, checked as a box does it.
    let mut ban = ban(&key(1), member(5).id(), 7, "spam");
    ban = by_admin(&agent, ban).unwrap();
    Admin::new(&agent.key).check(&ban).unwrap();
    // The same signature as `ssh-keygen` makes.
    vault.write("text", "some text");
    vault.run(
        "ssh-keygen",
        &[
            "-q",
            "-Y",
            "sign",
            "-n",
            "freechan-ban",
            "-f",
            "page.pub",
            "text",
        ],
        "",
    );
    let theirs = fs::read_to_string(vault.folder.join("text.sig")).unwrap();
    let theirs: String = theirs
        .lines()
        .filter(|line| !line.starts_with("---"))
        .collect();
    let theirs =
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, theirs).unwrap();
    let ours = agent
        .sign_bytes(&envelope("freechan-ban", b"some text"))
        .unwrap();
    assert_eq!(theirs[theirs.len() - 64..], ours[..]);
}

#[test]
fn openssh_reads_our_certificates_and_skeletonkeys() {
    let vault = Vault::new("certificate");
    let issuer = Agent::open(&vault.folder, "page").unwrap();
    let approval = approved(&key(1)).approval;
    let member = admit(public(&admin()), &issuer, &approval, key(5), 1_798_329_600);
    let certificate = certificate_text(&member.credential.certificate, &issuer.key, &member.id());
    vault.write("member-cert.pub", &certificate);
    let shown = vault.run("ssh-keygen", &["-L", "-f", "member-cert.pub"], "");
    for part in [
        "user certificate",
        "Key ID: \"freechan\"",
        "Serial: 0",
        "member\n",
    ] {
        assert!(shown.contains(part), "{shown}");
    }
    // OpenSSH checks the signature of the certificate when it signs a text with it.
    let whole = vault.folder.join("member");
    vault.write("member", member.export());
    fs::set_permissions(&whole, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    let public = vault.run("ssh-keygen", &["-y", "-f", "member"], "");
    assert_eq!(public_key(&public).unwrap(), member.id());
    vault.run("ssh-add", &["-q", "member"], "");
    vault.write("text", "some text");
    vault.run(
        "ssh-keygen",
        &[
            "-q",
            "-Y",
            "sign",
            "-n",
            "a",
            "-f",
            "member-cert.pub",
            "text",
        ],
        "",
    );
    let by = public_text(&issuer.key, "").replacen("ssh-", "member cert-authority ssh-", 1);
    vault.write("signers", by);
    let verify = [
        "-Y", "verify", "-f", "signers", "-I", "member", "-n", "a", "-s", "text.sig",
    ];
    vault.run("ssh-keygen", &verify, "some text");
}

#[test]
fn a_failure_of_the_agent_has_a_reason() {
    let vault = Vault::new("failure");
    let agent = |name: &str| Agent::open(&vault.folder, name);
    let error = |name: &str| agent(name).unwrap().sign_bytes(b"x").unwrap_err();
    assert!(agent("admin").is_err());
    vault.write("admin.pub", public_text(&public(&key(1)), "admin"));
    assert!(error("admin").contains("no answer"));
    // It runs, but it does not have this key.
    vault.write("page.pub", public_text(&public(&key(1)), "page"));
    assert!(error("page").contains("did not sign"));
}

#[test]
fn only_a_public_ed25519_key_is_taken() {
    let honest = public_text(&public(&key(5)), &name(&public(&key(5))));
    assert_eq!(public_key(&honest), Ok(public(&key(5))));
    let secret = member(5).export();
    let mut weak = [0; 32];
    weak[0] = 1;
    for wrong in [
        "",
        "ssh-ed25519",
        &honest.replace("ed25519", "rsa"),
        &honest.replace("AAAAC3", "AAAAC4"),
        &honest[..60],
        &secret,
        &public_text(&weak.into(), "fits any signature"),
    ] {
        let why = public_key(wrong).unwrap_err();
        assert!(why.contains("not a public Ed25519 key"), "{why}");
    }
}
