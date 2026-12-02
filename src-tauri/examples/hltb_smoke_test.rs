use anyhow::Result;
use moth_lib::hltb;

fn main() -> Result<()> {
    let client = reqwest::blocking::Client::new();
    let query = "Hades";
    println!("establishing an HLTB session (real site) once, then searching for '{query}'...");
    let session = hltb::establish_session(&client);
    let results = hltb::search(&client, &session, query)?;
    println!("results: {}", results.len());
    for r in results.iter().take(5) {
        println!("  '{}' similarity={:.2} main={:?} extra={:?} completionist={:?}", r.game_name, r.similarity, r.main_story, r.main_extra, r.completionist);
    }

    let best = results.iter().max_by(|a, b| a.similarity.partial_cmp(&b.similarity).unwrap());
    match best {
        Some(b) if b.similarity >= 0.85 => println!("\nOK: confident match found ('{}', similarity {:.2})", b.game_name, b.similarity),
        Some(b) => {
            println!("\nFAILED: best match too low confidence ('{}', similarity {:.2})", b.game_name, b.similarity);
            std::process::exit(1);
        }
        None => {
            println!("\nFAILED: no results at all");
            std::process::exit(1);
        }
    }
    Ok(())
}
