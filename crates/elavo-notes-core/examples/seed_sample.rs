//! Write fictional sample notes into a scratch folder:
//! `cargo run -p elavo-notes-core --example seed_sample -- /tmp/scratch/notes`
//! The folder is emptied of `.md` files first.

use std::fs;
use std::time::{Duration, SystemTime};

/// (folder, note, age in seconds)
const NOTES: &[(&str, &str, u64)] = &[
    ("Home", "# Wall repair\n\n## Preparation & Sealing\n- [x] **Clean the wall** and remove loose paint with a scraper\n- [x] **Fill the cracks** with spackle and let it dry overnight\n- [ ] **Sand smooth** with 220 grit, then wipe the dust\n- [ ] **Prime** the patched areas before painting\n\n## Paint\n- [ ] Cut in the edges first\n- [ ] Two coats, four hours apart\n\n#home #weekend\n", 30 * 86400),
    ("Home", "# Clickwheel\n\nA small iPod-style wheel for the desk lamp.\n\n## Parts\n- Rotary encoder\n  - 24 detents\n  - Push switch\n- Small OLED\n\n**Wiring is the hard part.**\n\n#projects\n", 33 * 86400),
    ("Travel", "# Packing\n- [ ] Passport\n- [ ] Charger\n- [x] Sunscreen\n\n#trip\n", 2 * 86400),
];
/// (note, age in seconds), at the top level
const ROOT_NOTES: &[(&str, u64)] = &[
    ("# Trip to Big Sur\n\nLeave Friday after lunch, back Sunday night.\n\n## Pack\n- Layers and a rain shell\n- Camera and the wide lens\n- [x] Book the campsite at Kirk Creek\n- [ ] Fill the cooler\n\n## Stops\n1. Bixby Bridge at sunset\n2. McWay Falls\n3. Nepenthe for lunch\n\n> Check the Highway 1 road status before leaving.\n", 25 * 60),
    ("Grocery list\n- Leeks\n- Potatoes\n- Thyme\n- Oat milk\n- Eggs\n- Sourdough\n", 3 * 3600),
    ("# Book club picks\n\nNext meeting at Hana's, Dec 4.\n\n- **Piranesi** by Susanna Clarke (this month)\n- *The Remains of the Day*\n- Klara and the Sun\n", 26 * 3600),
    ("Sunday soup\nLeeks, potatoes, thyme, a little cream. Sweat the leeks slowly for 15 minutes, add stock, simmer 25, blend half.\n", 3 * 86400),
    ("# Garden\n\nRaise the beds on the south side this spring.\n\n- Tomatoes and basil in the same pot\n- A second row of beans\n- Check the drip line for leaks\n", 6 * 86400),
    ("Gift ideas\nMaya: a good chef's knife\nTheo: film for the old Pentax\nMom: the blue scarf from the market\n", 12 * 86400),
    ("Quotes\n\"The beauty of the House is immeasurable; its kindness infinite.\"\n", 40 * 86400),
];

fn main() {
    let dir = std::env::args().nth(1).expect("usage: seed_sample DIR");
    let notes = elavo_notes_core::Notes::open(&dir).unwrap();
    for folder in std::iter::once(String::new()).chain(notes.folders()) {
        let Ok(entries) = fs::read_dir(notes.dir().join(&folder)) else { continue };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "md") {
                fs::remove_file(path).unwrap();
            }
        }
    }
    let age = |path: &std::path::Path, seconds: u64| {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(seconds)).unwrap();
    };
    for (text, seconds) in ROOT_NOTES {
        age(&notes.create(text).unwrap(), *seconds);
    }
    for (folder, text, seconds) in NOTES {
        age(&notes.create_in(folder, text).unwrap(), *seconds);
    }
    println!("seeded {} notes in {dir}", ROOT_NOTES.len() + NOTES.len());
}
