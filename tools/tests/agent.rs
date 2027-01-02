//! Works with the programs of OpenSSH, on throwaway keys in agents of their own.

use freechan_client::{certificate_text, name, public_text, secret_text};
use freechan_common::ssh::envelope;
use freechan_common::Admin;
use freechan_tools::{agent::*, testing::*, *};
use std::process::{Child, Command, Stdio};
use std::{fs, io::Write, path::PathBuf, time::Duration};

/// A folder with keys, each in an agent of its own, which end with the test.
struct Vault {
    folder: PathBuf,
    agents: Vec<Child>,
}

impl Vault {
    fn new(test: &str, keys: &[&str]) -> Self {
        let folder = std::env::temp_dir().join(format!("freechan-{test}-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let mut vault = Self {
            folder,
            agents: vec![],
        };
        for key in keys {
            let socket = vault.folder.join(key).with_extension("agent");
            let mut agent = Command::new("ssh-agent");
            let agent = agent.args(["-D", "-a"]).arg(&socket);
            vault
                .agents
                .push(agent.stdout(Stdio::null()).spawn().unwrap());
            for _ in 0..100 {
                if socket.exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            vault.run(
                "ssh-keygen",
                &["-q", "-t", "ed25519", "-N", "", "-C", "", "-f", key],
                "",
            );
            let mut add = Command::new("ssh-add");
            add.arg("-q")
                .arg(vault.folder.join(key))
                .env("SSH_AUTH_SOCK", &socket);
            assert!(add.status().unwrap().success());
        }
        vault
    }

    /// What `freechan-admin` says, after a yes. A failure comes with what it asked before.
    fn admin(&self, args: &[&str]) -> Result<String, String> {
        let mut run = Command::new(env!("CARGO_BIN_EXE_freechan-admin"));
        let run = run
            .args(args)
            .current_dir(&self.folder)
            .stdin(Stdio::piped());
        let mut run = run
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = run.stdin.take().unwrap().write_all(b"yes\n");
        let done = run.wait_with_output().unwrap();
        match done.status.success() {
            true => Ok(String::from_utf8(done.stdout).unwrap()),
            false => Err(String::from_utf8([done.stdout, done.stderr].concat()).unwrap()),
        }
    }

    /// Makes a board in the folder `b`, with contracts that are no real ones.
    fn start(&self) -> Result<String, String> {
        for program in ["index", "thread", "reputation", "profile", "page"] {
            self.write(&format!("{program}.wasm"), program);
        }
        self.admin(&[
            "start",
            "b",
            "127.0.0.1:1",
            ".",
            ".",
            "name",
            "motto",
            "tag",
        ])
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
        for agent in &mut self.agents {
            let _ = agent.kill();
            let _ = agent.wait();
        }
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn an_agent_signs_what_openssh_accepts() {
    let vault = Vault::new("agent", &["page"]);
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
    let vault = Vault::new("certificate", &["page"]);
    let issuer = Agent::open(&vault.folder, "page").unwrap();
    let approval = approved(&key(1)).approval;
    let member = admit(public(&admin()), &issuer, &approval, key(5), 1_798_329_600);
    let certificate = certificate_text(&member.credential.certificate, &issuer.key, &member.id());
    // As a file for OpenSSH, only the line in the frame.
    vault.write("member-cert.pub", certificate.lines().nth(1).unwrap());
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
fn openssh_reads_a_new_key_before_it_has_a_certificate() {
    let vault = Vault::new("new", &[]);
    let new = new_key();
    assert!(new != new_key());
    vault.write("new", secret_text(&new));
    let file = vault.folder.join("new");
    fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    let line = vault.run("ssh-keygen", &["-y", "-f", "new"], "");
    assert_eq!(public_text(&public(&new), "freechan"), line);
}

#[test]
fn a_failure_of_the_agent_has_a_reason() {
    let vault = Vault::new("failure", &["page"]);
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

#[test]
fn an_issuer_admits_members_and_keeps_the_list_of_them() {
    let vault = Vault::new("board", &["admin", "issuer", "page"]);
    vault.write("page.number", "0");
    vault.start().unwrap();
    for name in ["admin", "issuer", "page"] {
        let file = format!("{name}.agent");
        std::os::unix::fs::symlink(vault.folder.join(&file), vault.folder.join("b").join(&file))
            .unwrap();
    }
    let text = |name: &str| fs::read_to_string(vault.folder.join(name)).unwrap();
    let certify = |key: &str| vault.admin(&["certify", "b", key]);
    let [one, two] = [5, 6].map(|seed| public_text(&public(&key(seed)), ""));

    assert!(certify(&one).unwrap_err().contains("not approved yet"));
    assert!(vault.admin(&["approve", "b", "page.pub"]).is_err());
    vault.admin(&["approve", "b", "issuer.pub"]).unwrap();
    // A second approval would change the day of every member.
    let board = text("b/board.json");
    let again = vault.admin(&["approve", "b", "issuer.pub"]);
    assert!(again.unwrap_err().contains("approved already"));
    assert_eq!(text("b/board.json"), board);

    let link = "https://freenet.org/open#raAq/?room=DBrn";
    vault.admin(&["room", "b", link]).unwrap();
    assert!(text("b/board.json").contains(link));
    assert!(vault.admin(&["room", "b", "DBrn"]).is_err());
    assert!(text("b/board.json").contains(link));
    vault.admin(&["room", "b"]).unwrap();
    assert_eq!(text("b/board.json"), board);

    for name in ["admin.pub", "issuer.pub", "page.pub"] {
        assert!(certify(&text(name))
            .unwrap_err()
            .contains("a key of the board"));
    }
    let certificate = certify(&one).unwrap();
    let board = freechan_client::Board::from_json(&board).unwrap();
    let secret = member(5).export();
    let (secret, _) = secret.split_at(secret.find("-----BEGIN SKELETONKEY").unwrap());
    let whole = format!("{secret}{certificate}");
    let read = freechan_client::Member::read(&whole, &board);
    assert_eq!(read.map(|read| read.id()), Ok(public(&key(5))));

    // Someone edited the list, and left out the end of the last line.
    let issued = fs::read_dir(vault.folder.join("b/issued")).unwrap();
    let issued = issued.last().unwrap().unwrap().path();
    fs::write(&issued, fs::read_to_string(&issued).unwrap().trim_end()).unwrap();
    certify(&two).unwrap();
    let list = fs::read_to_string(&issued).unwrap();
    let list = list.lines().filter(|line| !line.is_empty());
    let list: Result<Vec<_>, _> = list.map(public_key).collect();
    assert_eq!(list, Ok(vec![public(&key(5)), public(&key(6))]));

    // Also when the same key comes with another comment.
    let before = fs::read_to_string(&issued).unwrap();
    let again = certify(&public_text(&public(&key(5)), "again")).unwrap_err();
    let known = format!(
        "certified already: {}",
        freechan_client::name(&public(&key(5)))
    );
    assert!(again.contains(&known), "{again}");
    assert_eq!(fs::read_to_string(&issued).unwrap(), before);
}

#[test]
fn a_board_starts_only_with_the_number_of_its_webui() {
    let vault = Vault::new("number", &["admin", "issuer", "page"]);
    let start = || vault.start();
    assert!(start().unwrap_err().contains("page.number"));
    for wrong in ["", "x", "-1", "1.5", "1 2", "18446744073709551616"] {
        vault.write("page.number", wrong);
        assert!(start().unwrap_err().contains("page.number"), "{wrong}");
    }
    assert!(!vault.folder.join("b").exists());

    vault.write("page.number", "18446744073709551615\n");
    let key = freechan_tools::agent::read_public(&vault.folder.join("page.pub")).unwrap();
    let settings = freechan_page::settings(&key, u64::MAX);
    let address = *freechan_client::contract(b"page", settings).key().id();
    let shown = start().unwrap();
    assert!(shown.contains(&address.to_string()), "{shown}");
    // It says where the next webUI goes, before anything is signed. There is no agent here.
    vault.write("b/page.tar.xz", "webui");
    let shown = vault.admin(&["page", "b"]).unwrap_err();
    assert!(shown.contains(&address.to_string()), "{shown}");
    fs::remove_file(vault.folder.join("b/page.version")).unwrap();
    fs::remove_file(vault.folder.join("b/page.number")).unwrap();
    assert!(vault
        .admin(&["page", "b"])
        .unwrap_err()
        .contains("page.number"));
    assert!(!vault.folder.join("b/page.version").exists());
}
