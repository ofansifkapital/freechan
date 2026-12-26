//! Holds the keys of a board. Run it on a computer that is never online. It only reads and writes
//! files.

use freechan_client::{day, name, read};
use freechan_common::v2::pack;
use freechan_tools::{end, keys::Keys, now, request::Request};
use std::{fs, io::Write, path::Path, process::ExitCode};

const USAGE: &str = "usage:
  freechan-keys new <folder>                   make the keys of a new board, in a new folder
  freechan-keys members <folder> <number>      make SkeletonKeys, to hand out
  freechan-keys sign <folder> <request>        show a request, ask, and sign it";

fn main() -> ExitCode {
    end(run())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["new", folder] => {
            Keys::make(Path::new(folder), now())?;
            println!("made {folder}. Keep a copy of it that is also offline: nobody can replace these keys.");
            println!("Only {folder}/public.json may leave this computer.");
            let today = day(now()).unwrap_or_default();
            println!(
                "The board begins today, {today}. If that is wrong, set the clock and start again."
            );
        }
        ["members", folder, number] => {
            let keys = Keys::read(Path::new(folder))?;
            let number: usize = number.parse().map_err(|_| USAGE)?;
            for _ in 0..number {
                let (file, member) = keys.admit(now())?;
                println!("{}: {}", name(&member.id()), file.display());
            }
        }
        ["sign", folder, file] => {
            let keys = Keys::read(Path::new(folder))?;
            let request = fs::read(file).map_err(|e| format!("{file}: {e}"))?;
            let request: Request =
                read(&request).map_err(|_| format!("{file}: this is not a request"))?;
            request.check(&keys.public)?;
            print!("{}\nSign this? Type yes: ", request.describe());
            std::io::stdout().flush().map_err(|e| e.to_string())?;
            let mut answer = String::new();
            std::io::stdin()
                .read_line(&mut answer)
                .map_err(|e| e.to_string())?;
            if answer.trim() != "yes" {
                return Err("nothing was signed".into());
            }
            let signed = file.strip_suffix(".request").unwrap_or(file).to_string() + ".signed";
            fs::write(&signed, pack(&request.sign(&keys, now())?))
                .map_err(|e| format!("{signed}: {e}"))?;
            println!("wrote {signed}");
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
