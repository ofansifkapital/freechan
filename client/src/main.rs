//! Reads a board from the command line.

use freechan_client::{ago, front_page, posts, Board, Node};
use freechan_index::ModeState;

#[tokio::main]
async fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [host, board] = &args[..] else {
        return Err("usage: freechan-client <host:port of the node> <board.json>".into());
    };
    let board = std::fs::read_to_string(board).map_err(|e| format!("{board}: {e}"))?;
    let board = Board::from_json(&board)?;
    let mut node = Node::connect(&format!("http://{host}")).await?;
    let Some(ModeState::Index(index)) = node.read(board.front_page().id()).await? else {
        return Err("Freenet cannot find this board".into());
    };
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
    let page = front_page(&index, now);
    println!("{}\n", board.name);
    for row in page.threads {
        println!("{}\n  {}", row.title, row.excerpt.replace('\n', " "));
        let tags = row.tags.join(" / ");
        println!(
            "  {}, {}, / {tags} /",
            ago(row.posted, now),
            posts(row.posts)
        );
        for line in row.newest {
            println!(
                "    {} ({})",
                line.text.replace('\n', " "),
                ago(line.posted, now)
            );
        }
    }
    Ok(())
}
