//! Story generation from the words you know.
//!
//! Writes short, correct Italian stories out of sentence patterns, using only
//! words you know (familiar or mastered), plus a few new ones if you ask. It
//! runs on the phone with no model. When the Stories model is ready, it can
//! replace `generate` and keep the rest (vocabulary, saving as a book).
//!
//! - Make one:  `stories::create_story(&root, &options)` → the new book's id
//! - Topics:    `store::read(stories::topics)` → the places you can pick

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{Connection, Result};

// ─── Word lists ────────────────────────────────────────────────────────────
// Which nouns can do what. Ids point into the starter kit.

/// People and animals: they can be the one doing something.
const CHARACTERS: &[&str] = &[
    "noun-uomo", "noun-donna", "noun-amico", "noun-amica", "noun-padre", "noun-madre", "noun-figlio", "noun-figlia",
    "noun-bambino", "noun-bambina", "noun-ragazzo", "noun-ragazza", "noun-fratello", "noun-sorella", "noun-nonno",
    "noun-nonna", "noun-zio", "noun-cugino", "noun-cane", "noun-gatto", "noun-studente", "noun-insegnante",
    "noun-medico", "noun-signore", "noun-signora", "noun-marito", "noun-moglie", "noun-vicino",
];
const FOOD: &[&str] = &["noun-pane", "noun-carne", "noun-frutta", "noun-pesce", "noun-cibo", "noun-colazione", "noun-pranzo", "noun-cena"];
const DRINKS: &[&str] = &["noun-acqua", "noun-vino", "noun-caffe", "noun-latte"];
const THINGS: &[&str] = &[
    "noun-libro", "noun-chiave", "noun-borsa", "noun-telefono", "noun-regalo", "noun-foto", "noun-penna",
    "noun-lettera", "noun-giornale", "noun-scarpa", "noun-vestito", "noun-macchina",
];
const READING: &[&str] = &["noun-libro", "noun-lettera", "noun-giornale"];

/// Places, with how you say "at / to" each one.
pub const PLACES: &[(&str, &str)] = &[
    ("noun-casa", "a casa"),
    ("noun-scuola", "a scuola"),
    ("noun-mare", "al mare"),
    ("noun-citta", "in città"),
    ("noun-cucina", "in cucina"),
    ("noun-bagno", "in bagno"),
    ("noun-giardino", "in giardino"),
    ("noun-ristorante", "al ristorante"),
    ("noun-mercato", "al mercato"),
    ("noun-negozio", "in negozio"),
    ("noun-ufficio", "in ufficio"),
    ("noun-stazione", "alla stazione"),
    ("noun-spiaggia", "in spiaggia"),
    ("noun-montagna", "in montagna"),
    ("noun-piazza", "in piazza"),
    ("noun-chiesa", "in chiesa"),
    ("noun-ospedale", "all'ospedale"),
    ("noun-aeroporto", "all'aeroporto"),
    ("noun-albergo", "in albergo"),
    ("noun-campagna", "in campagna"),
];

/// Present tense, he/she form. Regular verbs are worked out in `third_person`.
const IRREGULAR: &[(&str, &str)] = &[
    ("essere", "è"), ("avere", "ha"), ("fare", "fa"), ("andare", "va"), ("stare", "sta"), ("volere", "vuole"),
    ("bere", "beve"), ("dire", "dice"), ("venire", "viene"), ("dare", "dà"), ("potere", "può"), ("sapere", "sa"),
    ("dovere", "deve"), ("uscire", "esce"), ("rimanere", "rimane"), ("tenere", "tiene"), ("salire", "sale"),
];
/// -ire verbs that take -isc-: capire → capisce.
const ISC: &[&str] = &["capire", "finire", "pulire", "preferire", "spedire", "costruire", "guarire"];

/// "parlare" → "parla", "leggere" → "legge", "dormire" → "dorme", "capire" → "capisce".
pub fn third_person(infinitive: &str) -> String {
    if let Some((_, form)) = IRREGULAR.iter().find(|(v, _)| *v == infinitive) {
        return form.to_string();
    }
    if ISC.contains(&infinitive) {
        return format!("{}isce", &infinitive[..infinitive.len() - 3]);
    }
    let stem = &infinitive[..infinitive.len().saturating_sub(3)];
    match &infinitive[infinitive.len().saturating_sub(3)..] {
        "are" => {
            // cercare → cerca, mangiare → mangia
            format!("{stem}a")
        }
        _ => format!("{stem}e"),
    }
}

// ─── Vocabulary ────────────────────────────────────────────────────────────

/// A noun as the stories need it.
#[derive(Clone, PartialEq, Debug)]
pub struct Noun {
    pub id: String,
    /// with its article: "il cane", "l'acqua"
    pub text: String,
    pub article: String,
    pub feminine: bool,
}

impl Noun {
    /// "il cane" → "un cane", "l'acqua" → "un'acqua", "lo studente" → "uno studente".
    pub fn indefinite(&self) -> String {
        let bare = self.bare();
        match (self.article.as_str(), self.feminine) {
            ("lo", _) => format!("uno {bare}"),
            ("la", _) => format!("una {bare}"),
            ("l'", true) => format!("un'{bare}"),
            ("l'", false) => format!("un {bare}"),
            _ => format!("un {bare}"),
        }
    }

    /// Without the article: "il cane" → "cane".
    pub fn bare(&self) -> &str {
        let t = self.text.as_str();
        if let Some(rest) = t.strip_prefix("l'") {
            return rest;
        }
        t.split_once(' ').map(|(_, rest)| rest).unwrap_or(t)
    }
}

/// The words a story may use.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Vocab {
    pub nouns: Vec<Noun>,
    /// verb infinitives allowed (by id: "verb-mangiare")
    pub verbs: HashSet<String>,
    /// phrases and greetings allowed (by id: "intj-ciao")
    pub phrases: HashSet<String>,
    /// of the allowed words, the ones that are new (not known yet)
    pub new_words: HashSet<String>,
}

impl Vocab {
    fn noun(&self, id: &str) -> Option<&Noun> {
        self.nouns.iter().find(|n| n.id == id)
    }
    fn has_verb(&self, infinitive: &str) -> bool {
        self.verbs.contains(&format!("verb-{infinitive}"))
    }
    fn of(&self, ids: &[&str]) -> Vec<&Noun> {
        ids.iter().filter_map(|id| self.noun(id)).collect()
    }
}

/// Words the learner knows, plus up to `new_words` new ones from the lists above.
pub fn load_vocab(conn: &Connection, new_words: usize) -> Result<Vocab> {
    let mut rows = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT t.id, t.text, COALESCE(t.article, ''), COALESCE(t.gender, ''), COALESCE(p.status, 'locked'),
                    COALESCE(t.frequency_rank, 999999)
             FROM terms t LEFT JOIN term_progress p ON p.term_id = t.id
             WHERE t.type <> 'helper'
             ORDER BY COALESCE(t.frequency_rank, 999999)",
        )?;
        for row in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })? {
            rows.push(row?);
        }
    }

    let story_nouns: HashSet<&str> = CHARACTERS
        .iter()
        .chain(FOOD)
        .chain(DRINKS)
        .chain(THINGS)
        .copied()
        .chain(PLACES.iter().map(|(id, _)| *id))
        .collect();
    let story_verbs: HashSet<String> = TEMPLATE_VERBS.iter().map(|v| format!("verb-{v}")).collect();

    let mut vocab = Vocab::default();
    let mut added_new = 0;
    for (id, text, article, gender, status) in rows {
        let known = status == "familiar" || status == "mastered";
        let usable = story_nouns.contains(id.as_str()) || story_verbs.contains(&id) || GREETINGS.iter().any(|(g, _)| *g == id);
        if !usable {
            continue;
        }
        let allowed = if known {
            true
        } else if added_new < new_words {
            added_new += 1;
            vocab.new_words.insert(id.clone());
            true
        } else {
            false
        };
        if !allowed {
            continue;
        }
        if id.starts_with("noun-") {
            vocab.nouns.push(Noun { id, text, article, feminine: gender == "feminine" });
        } else if id.starts_with("verb-") {
            vocab.verbs.insert(id);
        } else {
            vocab.phrases.insert(id);
        }
    }
    Ok(vocab)
}

/// The places a story can be set in, for the topic chips: (place id, name).
pub fn topics(conn: &Connection) -> Result<Vec<(String, String)>> {
    let vocab = load_vocab(conn, 0)?;
    Ok(PLACES
        .iter()
        .filter_map(|(id, _)| vocab.noun(id).map(|n| (n.id.clone(), capitalize(n.bare()))))
        .collect())
}

// ─── Writing ───────────────────────────────────────────────────────────────

const TEMPLATE_VERBS: &[&str] = &[
    "essere", "andare", "stare", "mangiare", "bere", "volere", "avere", "guardare", "cercare", "trovare",
    "prendere", "leggere", "dormire", "parlare", "lavorare", "tornare", "dire",
];

/// Greetings and phrases a character can say: (id, how it's written).
const GREETINGS: &[(&str, &str)] = &[
    ("intj-ciao", "Ciao!"),
    ("intj-buongiorno", "Buongiorno!"),
    ("intj-buonasera", "Buonasera!"),
    ("intj-grazie", "Grazie!"),
    ("intj-prego", "Prego."),
    ("phr-come-stai", "Come stai?"),
    ("phr-sto-bene-grazie", "Sto bene, grazie."),
    ("intj-arrivederci", "Arrivederci!"),
    ("phr-per-favore", "Per favore."),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Length {
    Short,
    Longer,
}

#[derive(Clone, PartialEq, Debug)]
pub struct StoryOptions {
    /// new words to slip in (0 = only words you know)
    pub new_words: usize,
    pub length: Length,
    /// a place id to set the story in, if any
    pub topic: Option<String>,
    /// changes which sentences are picked; the time is fine
    pub seed: u64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Story {
    pub title: String,
    /// Markdown: "# Title" then paragraphs
    pub text: String,
    pub sentences: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StoryError {
    /// fewer usable words than a story needs
    NotEnoughWords,
    /// the book couldn't be saved
    Save,
}

impl StoryError {
    /// English, for `theme.t(...)`.
    pub fn message(self) -> &'static str {
        match self {
            StoryError::NotEnoughWords => "Learn at least 5 words first (make them familiar in Practice).",
            StoryError::Save => "Could not save the story.",
        }
    }
}

/// A small seeded random generator (splitmix64).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn pick<'a, T>(&mut self, list: &'a [T]) -> Option<&'a T> {
        if list.is_empty() {
            None
        } else {
            Some(&list[(self.next() % list.len() as u64) as usize])
        }
    }
    fn shuffle<T>(&mut self, list: &mut [T]) {
        for i in (1..list.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            list.swap(i, j);
        }
    }
}

pub fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// One line of the story. Dialogue lines get their own paragraph.
struct Line {
    /// who does it (for narrative lines): "la donna"
    subject: String,
    /// the rest: "mangia il pane." — or the whole line for dialogue
    rest: String,
    dialogue: bool,
}

impl Line {
    fn full(&self) -> String {
        if self.dialogue { self.rest.clone() } else { format!("{} {}", capitalize(&self.subject), self.rest) }
    }
}

/// Animals don't read, work or chat.
const ANIMALS: &[&str] = &["noun-cane", "noun-gatto"];

/// Write a story from `vocab`. Fails if there isn't a character, a verb and
/// something to do with it.
pub fn generate(vocab: &Vocab, options: &StoryOptions) -> std::result::Result<Story, StoryError> {
    let mut rng = Rng(options.seed ^ 0x5eed);
    let characters = vocab.of(CHARACTERS);
    let people: Vec<&Noun> = characters.iter().copied().filter(|c| !ANIMALS.contains(&c.id.as_str())).collect();
    // a person leads when there is one; an animal can be the friend
    let lead_pool = if people.is_empty() { &characters } else { &people };
    let Some(hero) = rng.pick(lead_pool).copied() else { return Err(StoryError::NotEnoughWords) };
    let friend = people
        .iter()
        .copied()
        .find(|c| c.id != hero.id)
        .or_else(|| characters.iter().copied().find(|c| c.id != hero.id));

    let places: Vec<(&Noun, &str)> = PLACES.iter().filter_map(|(id, at)| vocab.noun(id).map(|n| (n, *at))).collect();
    let topic: Option<(&Noun, &str)> = options
        .topic
        .as_ref()
        .and_then(|t| places.iter().find(|(n, _)| &n.id == t).copied());
    let food = vocab.of(FOOD);
    let drinks = vocab.of(DRINKS);
    let things = vocab.of(THINGS);
    let reading = vocab.of(READING);

    let mut lines: Vec<Line> = Vec::new();

    // every sentence the words allow, for the hero (and sometimes the friend)
    let who: Vec<&Noun> = std::iter::once(hero).chain(friend).collect();
    for (k, s) in who.iter().enumerate() {
        let animal = ANIMALS.contains(&s.id.as_str());
        let mut say = |rest: String| lines.push(Line { subject: s.text.clone(), rest, dialogue: false });
        let place_list: Vec<(&Noun, &str)> = match topic {
            Some(t) if k == 0 => vec![t],
            _ => places.clone(),
        };
        if vocab.has_verb("essere") {
            if let Some((_, at)) = rng.pick(&place_list) {
                say(format!("è {at}."));
            }
        }
        if vocab.has_verb("andare") {
            if let Some((_, at)) = rng.pick(&place_list) {
                say(format!("va {at}."));
            }
        }
        if vocab.has_verb("tornare") {
            if let Some((_, at)) = rng.pick(&place_list) {
                say(format!("torna {at}."));
            }
        }
        if vocab.has_verb("lavorare") && !animal {
            if let Some((_, at)) = rng.pick(&place_list) {
                say(format!("lavora {at}."));
            }
        }
        if vocab.has_verb("mangiare") {
            if let Some(f) = rng.pick(&food) {
                say(format!("mangia {}.", f.text));
            }
        }
        if vocab.has_verb("bere") {
            if let Some(d) = rng.pick(&drinks) {
                say(format!("beve {}.", d.text));
            }
        }
        if vocab.has_verb("volere") {
            let wants: Vec<&Noun> = food.iter().chain(&drinks).chain(&things).copied().collect();
            if let Some(w) = rng.pick(&wants) {
                say(format!("vuole {}.", w.text));
            }
        }
        if vocab.has_verb("avere") {
            if let Some(t) = rng.pick(&things) {
                say(format!("ha {}.", t.indefinite()));
            }
        }
        for verb in ["guardare", "cercare", "trovare", "prendere"] {
            if vocab.has_verb(verb) {
                if let Some(t) = rng.pick(&things) {
                    say(format!("{} {}.", third_person(verb), t.text));
                }
            }
        }
        if vocab.has_verb("leggere") && !animal {
            if let Some(r) = rng.pick(&reading) {
                say(format!("legge {}.", r.text));
            }
        }
        if vocab.has_verb("dormire") {
            say("dorme.".to_string());
        }
        if vocab.has_verb("stare") {
            say("sta bene.".to_string());
        }
        if vocab.has_verb("parlare") && !animal {
            if let Some(other) = who.iter().find(|o| o.id != s.id) {
                say(format!("parla con {}.", other.text));
            }
        }
    }

    // a little dialogue: greetings in the order people use them
    let has = |id: &str| vocab.phrases.contains(id);
    let mut exchange: Vec<&str> = Vec::new();
    if has("intj-ciao") {
        exchange.extend(["Ciao!", "Ciao!"]);
    } else if has("intj-buongiorno") {
        exchange.extend(["Buongiorno!", "Buongiorno!"]);
    }
    if has("phr-come-stai") && has("phr-sto-bene-grazie") {
        exchange.extend(["Come stai?", "Sto bene, grazie."]);
    }
    if has("intj-grazie") && has("intj-prego") {
        exchange.extend(["Grazie!", "Prego."]);
    }
    let goodbye = has("intj-arrivederci");
    let mut dialogue: Vec<Line> = Vec::new();
    let mut closing: Option<Line> = None;
    let talkers = friend.filter(|f| !ANIMALS.contains(&f.id.as_str()) && !ANIMALS.contains(&hero.id.as_str()));
    if let Some(friend) = talkers {
        let speakers = [hero, friend];
        let line = |i: usize, g: &str| {
            let who = speakers[i % 2];
            let rest = if vocab.has_verb("dire") { format!("«{g}» dice {}.", who.text) } else { format!("{}: «{g}»", capitalize(&who.text)) };
            Line { subject: who.text.clone(), rest, dialogue: true }
        };
        for (i, g) in exchange.iter().enumerate() {
            dialogue.push(line(i, g));
        }
        if goodbye {
            closing = Some(line(0, "Arrivederci!"));
        }
    }

    // pick sentences: the first one sets the scene, the rest are shuffled
    let mut body: Vec<Line> = Vec::new();
    for l in lines.drain(..) {
        if !body.iter().any(|b: &Line| b.full() == l.full()) {
            body.push(l);
        }
    }
    if body.is_empty() || body.len() + dialogue.len() < 3 {
        return Err(StoryError::NotEnoughWords);
    }
    let first = body
        .iter()
        .position(|l| l.subject == hero.text && (l.rest.starts_with("è ") || l.rest.starts_with("va ")))
        .unwrap_or(0);
    let opening = body.remove(first);
    rng.shuffle(&mut body);
    let (want, take_dialogue): (usize, usize) = match options.length {
        Length::Short => (6, 2),
        Length::Longer => (12, 4),
    };
    let mut picked: Vec<Line> = vec![opening];
    picked.extend(body.into_iter().take(want.saturating_sub(1 + dialogue.len().min(take_dialogue))));
    // dialogue goes after the opening
    let insert_at = 1;
    for (i, d) in dialogue.into_iter().take(take_dialogue).enumerate() {
        picked.insert(insert_at + i, d);
    }

    if let Some(c) = closing {
        picked.push(c);
    }

    // paragraphs: up to three narrative sentences each; dialogue lines alone.
    // A sentence with the same subject as the one before drops it, as Italian does:
    // "La donna mangia il pane. Beve l'acqua."
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut last_subject = String::new();
    for line in &picked {
        if line.dialogue {
            if !current.is_empty() {
                paragraphs.push(current.join(" "));
                current.clear();
            }
            paragraphs.push(line.rest.clone());
            last_subject.clear();
        } else {
            let text = if line.subject == last_subject && !current.is_empty() { capitalize(&line.rest) } else { line.full() };
            current.push(text);
            last_subject = line.subject.clone();
            if current.len() == 3 {
                paragraphs.push(current.join(" "));
                current.clear();
                last_subject.clear();
            }
        }
    }
    if !current.is_empty() {
        paragraphs.push(current.join(" "));
    }

    // the title names the hero and where the story opens
    let opening_at = picked
        .first()
        .and_then(|l| l.rest.strip_prefix("è ").or_else(|| l.rest.strip_prefix("va ")))
        .map(|at| at.trim_end_matches('.').to_string());
    let place = topic.map(|(_, at)| at.to_string()).or(opening_at);
    let title = match place {
        Some(at) => format!("{} {at}", capitalize(&hero.text)),
        None => capitalize(&hero.text),
    };
    let text = format!("# {title}\n\n{}\n", paragraphs.join("\n\n"));
    Ok(Story { title, text, sentences: picked.len() })
}

/// Write a story from the database's words and save it as a generated book.
/// Returns the new book's id. Call `data.refresh_after_media()` after.
pub fn create_story(root: &Path, options: &StoryOptions) -> std::result::Result<String, StoryError> {
    let vocab = crate::store::read(|c| load_vocab(c, options.new_words)).ok_or(StoryError::Save)?;
    let story = generate(&vocab, options)?;
    let hint = format!("{:x}", options.seed);
    let book = crate::library::prepare_text(root, &story.text, true, &story.title, None, "generated", &hint, None)
        .map_err(|_| StoryError::Save)?;
    // register it, and note what it adds to the Vault ("up next" words, the toast)
    match crate::store::write(|tx| {
        let report = crate::library::register_book(tx, &book)?;
        crate::vault_news::record_story(tx, &report.book_id, &story.text)?;
        Ok(report)
    }) {
        Some(report) => Ok(report.book_id),
        None => {
            let _ = std::fs::remove_dir_all(root.join(&book.folder));
            Err(StoryError::Save)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noun(id: &str, text: &str, article: &str, feminine: bool) -> Noun {
        Noun { id: id.into(), text: text.into(), article: article.into(), feminine }
    }

    fn starter_vocab() -> Vocab {
        let mut v = Vocab::default();
        v.nouns = vec![
            noun("noun-cane", "il cane", "il", false),
            noun("noun-donna", "la donna", "la", true),
            noun("noun-acqua", "l'acqua", "l'", true),
            noun("noun-pane", "il pane", "il", false),
            noun("noun-casa", "la casa", "la", true),
            noun("noun-mare", "il mare", "il", false),
            noun("noun-libro", "il libro", "il", false),
        ];
        for verb in ["essere", "andare", "mangiare", "bere", "avere", "dormire", "parlare"] {
            v.verbs.insert(format!("verb-{verb}"));
        }
        v.phrases.insert("intj-ciao".into());
        v.phrases.insert("phr-come-stai".into());
        v
    }

    #[test]
    fn only_the_story_is_kept() {
        let answer = "PLAN:\n1. Marco is home.\n2. No coffee.\n3. Bar.\nSTORY:\nMarco è a casa. Vuole un caffè.";
        assert_eq!(story_text(answer), "Marco è a casa. Vuole un caffè.");
        assert_eq!(story_text("**Story:** Sara va al mare."), "Sara va al mare.");
        assert_eq!(story_text("PLAN:\n1. a\n2. b\n\nLuca dorme."), "Luca dorme.");
        assert_eq!(story_text("Luca dorme."), "Luca dorme.");
    }

    #[test]
    fn characters_get_names_from_the_right_list() {
        let mut rng = Rng(7);
        let women = name_choices(Role::Woman, "", &mut rng, &[], 5);
        assert_eq!(women.len(), 5);
        assert!(women.iter().all(|n| NAMES_F.contains(n)));
        let men = name_choices(Role::Man, "", &mut rng, &[], 5);
        assert!(men.iter().all(|n| NAMES_M.contains(n)));
        assert!(name_choices(Role::Anyone, "la madre", &mut rng, &[], 3).iter().all(|n| NAMES_F.contains(n)));
        assert!(name_choices(Role::Anyone, "il cane", &mut rng, &[], 3).iter().all(|n| NAMES_PET.contains(n)));
        // the second character is never offered the first one's names
        let other = name_choices(Role::Woman, "", &mut rng, &women, 5);
        assert!(other.iter().all(|n| !women.contains(n)));
    }

    #[test]
    fn every_genre_has_templates_with_both_characters() {
        for g in GENRES {
            assert!(g.plans.len() >= 3, "{}", g.id);
            for p in g.plans {
                assert!(p.contains("{a}") && p.contains("{b}"), "{}: {p}", g.id);
            }
        }
        let romance = GENRES.iter().find(|g| g.id == "romance").unwrap();
        assert_eq!(romance.cast, [Role::Woman, Role::Man]);
    }

    #[test]
    fn forms_find_their_base() {
        let c = base_candidates("mangia");
        assert!(c.contains(&"mangiare".to_string()));
        assert!(base_candidates("beve").contains(&"bere".to_string()));
        assert!(base_candidates("contenti").contains(&"contento".to_string()));
        assert!(base_candidates("parlavano").contains(&"parlare".to_string()));
    }

    #[test]
    fn verbs_conjugate() {
        assert_eq!(third_person("parlare"), "parla");
        assert_eq!(third_person("mangiare"), "mangia");
        assert_eq!(third_person("leggere"), "legge");
        assert_eq!(third_person("dormire"), "dorme");
        assert_eq!(third_person("capire"), "capisce");
        assert_eq!(third_person("essere"), "è");
        assert_eq!(third_person("andare"), "va");
    }

    #[test]
    fn articles_turn_indefinite() {
        assert_eq!(noun("a", "il cane", "il", false).indefinite(), "un cane");
        assert_eq!(noun("a", "l'acqua", "l'", true).indefinite(), "un'acqua");
        assert_eq!(noun("a", "l'uomo", "l'", false).indefinite(), "un uomo");
        assert_eq!(noun("a", "lo studente", "lo", false).indefinite(), "uno studente");
        assert_eq!(noun("a", "la borsa", "la", true).indefinite(), "una borsa");
    }

    #[test]
    fn a_story_uses_only_allowed_words() {
        let vocab = starter_vocab();
        for seed in 0..30 {
            let story = generate(&vocab, &StoryOptions { new_words: 0, length: Length::Short, topic: None, seed }).unwrap();
            assert!(story.text.starts_with("# "));
            assert!(story.sentences >= 3);
            // nothing the vocab doesn't have
            for word in ["gatto", "vino", "legge", "lavora", "scuola"] {
                assert!(!story.text.contains(word), "seed {seed}: {word} in {}", story.text);
            }
        }
    }

    #[test]
    fn topic_sets_the_scene() {
        let vocab = starter_vocab();
        let story = generate(
            &vocab,
            &StoryOptions { new_words: 0, length: Length::Short, topic: Some("noun-mare".into()), seed: 7 },
        )
        .unwrap();
        assert!(story.title.ends_with("al mare"), "{}", story.title);
    }

    #[test]
    fn too_few_words_is_an_error() {
        let mut vocab = Vocab::default();
        vocab.nouns.push(noun("noun-pane", "il pane", "il", false));
        let r = generate(&vocab, &StoryOptions { new_words: 0, length: Length::Short, topic: None, seed: 1 });
        assert_eq!(r, Err(StoryError::NotEnoughWords));
    }

    #[test]
    fn longer_stories_are_longer() {
        let mut vocab = starter_vocab();
        vocab.nouns.push(noun("noun-gatto", "il gatto", "il", false));
        vocab.nouns.push(noun("noun-borsa", "la borsa", "la", true));
        for verb in ["guardare", "cercare", "trovare", "prendere", "stare"] {
            vocab.verbs.insert(format!("verb-{verb}"));
        }
        let short = generate(&vocab, &StoryOptions { new_words: 0, length: Length::Short, topic: None, seed: 3 }).unwrap();
        let long = generate(&vocab, &StoryOptions { new_words: 0, length: Length::Longer, topic: None, seed: 3 }).unwrap();
        assert!(long.sentences > short.sentences, "{} vs {}", long.sentences, short.sentences);
    }
}


// ═══ Stories written by the model ══════════════════════════════════════════
//
// The app picks a genre's plan, the characters and a place from words you
// know, and lists every word form you're allowed to read. The model writes the
// story; a grammar (GBNF) stops it from writing any word outside the list, and
// `check` reads the result again before it is saved.

/// A kind of story. It opens once you know `needs` of its words.
pub struct Genre {
    pub id: &'static str,
    /// English, for `theme.t(...)`
    pub name: &'static str,
    /// words that belong in this genre; the story leans on them
    pub words: &'static [&'static str],
    pub needs: usize,
    /// who the two characters are: {a} and {b} in the plans
    pub cast: [Role; 2],
    /// what happens, for the model: {a}, {b}, {place}, {thing}. Each has a
    /// small problem and a happy ending.
    pub plans: &'static [&'static str],
}

/// A character slot in a genre's template.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    /// named from `library::FEMALE_NAMES`
    Woman,
    /// named from `library::MALE_NAMES`
    Man,
    /// a person or animal you know the word for ("la madre", "il cane"),
    /// named to fit
    Anyone,
}

pub const GENRES: &[Genre] = &[
    Genre {
        id: "everyday",
        name: "Everyday life",
        words: &["noun-casa", "noun-famiglia", "noun-lavoro", "noun-scuola", "verb-dormire", "verb-lavorare", "verb-mangiare"],
        needs: 0,
        cast: [Role::Anyone, Role::Anyone],
        plans: &[
            "{a} is {place} and wants to see {b}. But {b} is busy all day. In the evening they meet and eat together.",
            "{a} can't find {thing}. {a} looks everywhere {place}. {b} helps, and they find it. {a} says thank you.",
            "{a} has a bad day: it rains and the bus is late. {b} calls and invites {a} for a coffee. Now the day is good.",
        ],
    },
    Genre {
        id: "food",
        name: "Food",
        words: &["noun-pane", "noun-vino", "noun-caffe", "noun-cena", "noun-pranzo", "noun-colazione", "noun-ristorante",
                 "noun-mercato", "noun-frutta", "noun-carne", "noun-pesce", "noun-cucina", "verb-mangiare", "verb-bere",
                 "verb-cucinare", "verb-ordinare"],
        needs: 3,
        cast: [Role::Anyone, Role::Anyone],
        plans: &[
            "{a} wants to cook dinner for {b}, but there is no bread. {a} goes to the market. The dinner is very good.",
            "{a} and {b} go to a restaurant {place}. The waiter brings the wrong food. They laugh and eat it anyway.",
            "{a} makes coffee for {b} in the morning. The coffee is too strong! They add milk and are happy.",
        ],
    },
    Genre {
        id: "travel",
        name: "Travel",
        words: &["noun-viaggio", "noun-treno", "noun-stazione", "noun-aereo", "noun-albergo", "noun-aeroporto", "noun-autobus",
                 "noun-vacanza", "noun-spiaggia", "verb-viaggiare", "verb-partire", "verb-arrivare"],
        needs: 3,
        cast: [Role::Anyone, Role::Anyone],
        plans: &[
            "{a} takes the train to visit {b}. The train is late. {b} waits at the station, and they hug.",
            "{a} and {b} are on holiday {place}. They lose the map. A kind man helps them find the hotel.",
            "{a} arrives {place} and doesn't know the way. {b} helps. In the end they become friends.",
        ],
    },
    Genre {
        id: "mystery",
        name: "Mystery",
        words: &["noun-chiave", "noun-notte", "noun-porta", "noun-lettera", "verb-cercare", "verb-trovare", "verb-nascondere",
                 "verb-scoprire", "noun-polizia", "word-segreto", "word-paura"],
        needs: 3,
        cast: [Role::Anyone, Role::Anyone],
        plans: &[
            "It is night. {a} hears a noise {place}. {a} calls {b}. They look together: it is only the cat.",
            "{a} finds a letter with no name {place}. Who wrote it? {b} helps to find out. The letter is from an old friend.",
            "{thing} is not there any more. {a} asks {b} questions. In the end {a} finds {thing} under the table.",
        ],
    },
    Genre {
        id: "romance",
        name: "Romance",
        words: &["noun-cuore", "verb-amare", "verb-baciare", "verb-abbracciare", "noun-fiore", "noun-regalo", "verb-innamorarsi",
                 "word-amore", "word-bacio"],
        needs: 3,
        cast: [Role::Woman, Role::Man],
        plans: &[
            "{a} and {b} meet {place}. They talk and laugh. {b} asks {a} to have a coffee with him. {a} says yes.",
            "{b} wants to give {a} a present, but he doesn't know what. He buys flowers. {a} is very happy.",
            "{a} waits for {b} {place}, but he is late. He arrives with a flower and says sorry. They hug.",
        ],
    },
];

/// A genre for the chips: open or not, and how many more words it needs.
#[derive(Clone, PartialEq, Debug)]
pub struct GenreStatus {
    pub id: String,
    pub name: &'static str,
    pub open: bool,
    /// words still to learn before it opens
    pub missing: u32,
}

/// Term ids of every word you know (familiar or mastered).
fn known_ids(conn: &Connection) -> Result<HashSet<String>> {
    conn.prepare("SELECT term_id FROM term_progress WHERE status IN ('familiar', 'mastered')")?
        .query_map([], |r| r.get(0))?
        .collect()
}

pub fn genres(conn: &Connection) -> Result<Vec<GenreStatus>> {
    let known = known_ids(conn)?;
    Ok(GENRES
        .iter()
        .map(|g| {
            let have = g.words.iter().filter(|w| known.contains(**w)).count();
            let missing = g.needs.saturating_sub(have) as u32;
            GenreStatus { id: g.id.to_string(), name: g.name, open: missing == 0, missing }
        })
        .collect())
}

/// Everything the model needs for one story.
#[derive(Clone, PartialEq, Debug)]
pub struct StoryPlan {
    pub title: String,
    /// instructions for the model (its "system" turn)
    pub system: String,
    /// the request (the "user" turn); the story model wraps both in its own chat format
    pub user: String,
    /// GBNF to lock the model to fixed sentence shapes; empty = write freely
    pub grammar: String,
    /// every word form you know, lower case
    pub allowed: HashSet<String>,
    /// your level: the highest level among the words you know ("A1" …)
    pub level: String,
    /// every name the model may give the characters (lower case): not
    /// counted as words by the check
    pub names: HashSet<String>,
    /// where it happens ("al mare"), for the title
    pub place: String,
    pub max_tokens: usize,
}

/// First names for the characters: the 40 common names in library.rs, so the
/// book check always knows they're names. Pets get pet names.
const NAMES_F: &[&str] = &crate::library::FEMALE_NAMES;
const NAMES_M: &[&str] = &crate::library::MALE_NAMES;
const NAMES_PET: &[&str] = &["Fido", "Birba", "Toby", "Luna"];

/// Which name list fits a character: a role, or for `Role::Anyone` the
/// noun you know ("la madre" → women's names, "il cane" → pet names).
fn name_list(role: Role, noun: &str) -> &'static [&'static str] {
    let bare = noun.split_once(' ').map(|(_, b)| b).unwrap_or(noun).trim_start_matches("l'");
    match role {
        Role::Woman => NAMES_F,
        Role::Man => NAMES_M,
        Role::Anyone if ["cane", "gatto", "cavallo", "uccello", "pesce"].contains(&bare) => NAMES_PET,
        Role::Anyone if noun.starts_with("la ") || noun.starts_with("una ") => NAMES_F,
        Role::Anyone => NAMES_M,
    }
}

/// `count` names from a character's list, in a random order, leaving out
/// names already offered to the other character. The model picks one.
fn name_choices(role: Role, noun: &str, rng: &mut Rng, taken: &[&str], count: usize) -> Vec<&'static str> {
    let mut free: Vec<&'static str> = name_list(role, noun).iter().copied().filter(|n| !taken.contains(n)).collect();
    // shuffle (Fisher–Yates)
    for i in (1..free.len()).rev() {
        let j = (rng.next() % (i as u64 + 1)) as usize;
        free.swap(i, j);
    }
    free.truncate(count);
    free
}

/// The story's title: the first character name in it and the place
/// ("Giulia al mare"), or the planned title if it has no name.
pub fn story_title(plan: &StoryPlan, story: &str) -> String {
    let tokens = crate::library::tokenize(story);
    let first_name = tokens.iter().find(|t| t.capital && plan.names.contains(&t.word)).map(|t| capitalize(&t.word));
    match first_name {
        Some(name) => format!("{name} {}", plan.place),
        None => plan.title.clone(),
    }
}

/// The story part of the model's answer. The model is asked to plan first
/// ("PLAN: … STORY: …"); only what follows the STORY line is the story.
pub fn story_text(answer: &str) -> String {
    let marker = ["STORY:", "Story:", "story:", "STORIA:", "Storia:"]
        .iter()
        .filter_map(|m| answer.rfind(m).map(|at| at + m.len()))
        .max();
    let text: String = match marker {
        Some(at) => answer[at..].to_string(),
        // no STORY line: drop a plan block (up to the first empty line) if there is one
        None if answer.trim_start().to_uppercase().starts_with("PLAN:") => answer
            .lines()
            .skip_while(|l| !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        None => answer.to_string(),
    };
    text.trim().trim_matches('*').trim().to_string()
}

/// Words you need to know (familiar or mastered) before a story can be written.
pub const MIN_KNOWN_WORDS: usize = 5;

/// How free stories are checked (see `check_story`): it must use at least
/// this many different words you know (fewer if you know fewer), and at most
/// this share of its words may be missing from the vocabulary list (verb
/// endings and other forms the list doesn't have count here).
pub const MIN_KNOWN_USED: usize = 3;
pub const MAX_OTHER_SHARE: f32 = 0.5;
/// Words one level above yours that a story may still use (they become
/// stretch words in the Vault). Anything two or more levels above is refused.
pub const MAX_ONE_ABOVE: usize = 3;

/// Why a story was turned down: an English reason for `theme.t`, and the
/// words that caused it, if any.
#[derive(Debug, Clone, PartialEq)]
pub struct Rejection {
    pub reason: &'static str,
    pub words: Vec<String>,
}

impl Rejection {
    fn new(reason: &'static str) -> Self {
        Rejection { reason, words: Vec::new() }
    }
}

fn level_rank(level: &str) -> u8 {
    match level {
        "A1" => 1,
        "A2" => 2,
        "B1" => 3,
        "B2" => 4,
        "C1" => 5,
        "C2" => 6,
        _ => 1,
    }
}

/// Is a freely written story readable for you? `Err` says why not (English,
/// for `theme.t`).
/// - at least 3 different sentences, not mostly repeats;
/// - no word above your level (new words at your level are welcome: they go
///   to the Vault when the story is saved);
/// - enough words you know, and not too many words the list doesn't know.
pub fn check_story(conn: &Connection, text: &str, plan: &StoryPlan) -> std::result::Result<(), Rejection> {
    let tokens = crate::library::tokenize(text);
    if tokens.len() < 6 {
        return Err(Rejection::new("it was too short"));
    }
    let sentences: Vec<&str> = text.split(['.', '!', '?']).map(str::trim).filter(|s| !s.is_empty()).collect();
    let mut unique = sentences.clone();
    unique.sort();
    unique.dedup();
    if unique.len() < 3 || unique.len() * 3 < sentences.len() * 2 {
        return Err(Rejection::new("it kept repeating itself"));
    }
    let mut names = crate::library::proper_names(&tokens);
    names.extend(plan.names.iter().cloned());
    let mine = level_rank(&plan.level);
    let (mut other, mut counted) = (0usize, 0usize);
    let mut known_used: HashSet<&str> = HashSet::new();
    let mut one_above: Vec<String> = Vec::new();
    let mut far_above: Vec<String> = Vec::new();
    for t in &tokens {
        if names.contains(&t.word) {
            continue;
        }
        counted += 1;
        if plan.allowed.contains(&t.word) {
            known_used.insert(t.word.as_str());
            continue;
        }
        let found = form_level(conn, &t.word);
        match found {
            Some(Some(level)) if level_rank(&level) > mine + 1 => {
                if !far_above.contains(&t.word) {
                    far_above.push(t.word.clone());
                }
            }
            Some(Some(level)) if level_rank(&level) > mine => {
                if !one_above.contains(&t.word) {
                    one_above.push(t.word.clone());
                }
            }
            Some(_) => {}      // a word at your level: a new word to learn
            None => other += 1, // a form or word the list doesn't have
        }
    }
    if !far_above.is_empty() || one_above.len() > MAX_ONE_ABOVE {
        far_above.extend(one_above);
        return Err(Rejection { reason: "it used words above your level", words: far_above });
    }
    let need = MIN_KNOWN_USED.min(plan.allowed.len().max(1));
    if counted == 0 || known_used.len() < need {
        return Err(Rejection::new("it used too few of your words"));
    }
    if other as f32 / counted as f32 > MAX_OTHER_SHARE {
        return Err(Rejection::new("it used too many unusual words"));
    }
    Ok(())
}

/// Irregular verb forms a story is likely to use, and their infinitive.
const IRREGULAR_FORMS: &[(&str, &str)] = &[
    ("è", "essere"), ("sono", "essere"), ("sei", "essere"), ("siamo", "essere"), ("siete", "essere"),
    ("era", "essere"), ("erano", "essere"), ("ero", "essere"), ("stato", "essere"), ("stata", "essere"),
    ("ho", "avere"), ("hai", "avere"), ("ha", "avere"), ("abbiamo", "avere"), ("avete", "avere"), ("hanno", "avere"),
    ("vado", "andare"), ("vai", "andare"), ("va", "andare"), ("andiamo", "andare"), ("vanno", "andare"),
    ("faccio", "fare"), ("fai", "fare"), ("fa", "fare"), ("facciamo", "fare"), ("fanno", "fare"), ("fatto", "fare"),
    ("sto", "stare"), ("stai", "stare"), ("sta", "stare"), ("stanno", "stare"),
    ("do", "dare"), ("dai", "dare"), ("dà", "dare"), ("danno", "dare"),
    ("dico", "dire"), ("dici", "dire"), ("dice", "dire"), ("diciamo", "dire"), ("dicono", "dire"), ("detto", "dire"),
    ("bevo", "bere"), ("bevi", "bere"), ("beve", "bere"), ("beviamo", "bere"), ("bevono", "bere"),
    ("posso", "potere"), ("puoi", "potere"), ("può", "potere"), ("possiamo", "potere"), ("possono", "potere"),
    ("voglio", "volere"), ("vuoi", "volere"), ("vuole", "volere"), ("vogliamo", "volere"), ("vogliono", "volere"),
    ("devo", "dovere"), ("devi", "dovere"), ("deve", "dovere"), ("dobbiamo", "dovere"), ("devono", "dovere"),
    ("vengo", "venire"), ("vieni", "venire"), ("viene", "venire"), ("vengono", "venire"),
    ("esco", "uscire"), ("esci", "uscire"), ("esce", "uscire"), ("escono", "uscire"),
    ("so", "sapere"), ("sai", "sapere"), ("sa", "sapere"), ("sanno", "sapere"),
    ("tengo", "tenere"), ("tiene", "tenere"), ("rimane", "rimanere"), ("sceglie", "scegliere"),
];

/// Endings a verb, noun or adjective form may carry, longest first.
const ENDINGS: &[&str] = &[
    "iscono", "avano", "evano", "ivano", "iamo", "isco", "isci", "isce", "ano", "ono", "ate", "ete", "ite",
    "ava", "eva", "iva", "avo", "evo", "ivo", "ato", "uto", "ito", "ata", "uta", "ita", "ati", "uti", "iti",
    "ate", "ò", "ì", "o", "i", "a", "e",
];

/// Words a form may come from: itself, its infinitive if irregular, and
/// guesses from the stem ("mangia" → mangiare, "contenti" → contento).
fn base_candidates(word: &str) -> Vec<String> {
    let mut out = vec![word.to_string()];
    if let Some((_, inf)) = IRREGULAR_FORMS.iter().find(|(f, _)| *f == word) {
        out.push((*inf).to_string());
    }
    for end in ENDINGS {
        if let Some(stem) = word.strip_suffix(end) {
            if stem.chars().count() < 2 {
                continue;
            }
            for tail in ["are", "ere", "ire", "o", "a", "e", "i"] {
                out.push(format!("{stem}{tail}"));
            }
            // "mangi" + "amo": the i of the stem is often dropped
            if !stem.ends_with('i') {
                out.push(format!("{stem}iare"));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The easiest level of any word this form may come from. `Some(None)`: a
/// helper word with no level. `None`: the list has nothing for it.
fn form_level(conn: &Connection, word: &str) -> Option<Option<String>> {
    let candidates = base_candidates(word);
    let marks = vec!["?"; candidates.len()].join(", ");
    // NULL (helper words) sorts first, then A1, A2, …
    let sql = format!(
        "SELECT level FROM terms WHERE normalized IN ({marks}) OR lower(text) IN ({marks}) ORDER BY level LIMIT 1"
    );
    let params = rusqlite::params_from_iter(candidates.iter().chain(candidates.iter()));
    conn.query_row(&sql, params, |r| r.get(0)).ok()
}

/// Every genre, open: shown if the genre lookup fails, so the chips never vanish.
pub fn all_genres_open() -> Vec<GenreStatus> {
    GENRES
        .iter()
        .map(|g| GenreStatus { id: g.id.to_string(), name: g.name, open: true, missing: 0 })
        .collect()
}



/// Elided helper forms that attach to the next word: "l'acqua", "un'amica".
const ELIDED: &[&str] = &["l'", "un'", "dell'", "all'", "dall'", "nell'", "sull'", "quell'", "c'", "d'"];

/// The word forms a term lets you read: nouns without their article, verbs
/// as infinitive and he/she form, other words as written.
fn forms(id: &str, text: &str, normalized: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    if id.starts_with("noun-") {
        let bare = lower.strip_prefix("l'").map(str::to_string).unwrap_or_else(|| {
            lower.split_once(' ').map(|(_, rest)| rest.to_string()).unwrap_or(lower.clone())
        });
        return vec![bare];
    }
    if id.starts_with("verb-") && (normalized.ends_with("are") || normalized.ends_with("ere") || normalized.ends_with("ire")) {
        return vec![normalized.to_string(), third_person(normalized)];
    }
    // phrases and everything else: each word in it
    crate::library::tokenize(&lower).into_iter().map(|t| t.word).collect()
}

fn gbnf_literal(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn alternatives(words: &[String]) -> String {
    if words.is_empty() {
        // a rule must match something; this one never comes up in a story
        return "\"~\"".to_string();
    }
    words.iter().map(|w| gbnf_literal(w)).collect::<Vec<_>>().join(" | ")
}

/// The grammar: up to four paragraphs of two to four sentences, each sentence
/// two to twelve allowed words, starting with a capital and ending in . ! or ?
pub fn grammar(allowed: &HashSet<String>) -> String {
    let mut plain: Vec<String> = allowed.iter().filter(|w| !w.ends_with('\'')).cloned().collect();
    let mut elided: Vec<String> = allowed.iter().filter(|w| w.ends_with('\'')).cloned().collect();
    plain.sort();
    elided.sort();
    let cap = |v: &[String]| v.iter().map(|w| capitalize(w)).collect::<Vec<_>>();
    format!(
        "root ::= para (\"\\n\\n\" para){{0,3}}\n\
         para ::= sentence (\" \" sentence){{1,3}}\n\
         sentence ::= first (sep word){{1,11}} end\n\
         sep ::= \" \" | \", \"\n\
         end ::= \".\" | \"!\" | \"?\"\n\
         first ::= eli-cap base | base-cap\n\
         word ::= eli base | base\n\
         base ::= {}\n\
         base-cap ::= {}\n\
         eli ::= {}\n\
         eli-cap ::= {}\n",
        alternatives(&plain),
        alternatives(&cap(&plain)),
        alternatives(&elided),
        alternatives(&cap(&elided)),
    )
}

/// Does the model's text use only allowed words, with at least three different sentences?
pub fn check(text: &str, allowed: &HashSet<String>) -> bool {
    let words = crate::library::tokenize(text);
    if words.is_empty() || words.iter().any(|t| !allowed.contains(&t.word) && !allowed.contains(&expand_back(&t.word))) {
        return false;
    }
    let sentences: Vec<&str> = text.split(['.', '!', '?']).map(str::trim).filter(|s| !s.is_empty()).collect();
    let mut unique = sentences.clone();
    unique.sort();
    unique.dedup();
    unique.len() >= 3 && unique.len() * 3 >= sentences.len() * 2 // not mostly repeats
}

/// The tokenizer writes "dov'" out as "dove"; the allowed list may hold either.
fn expand_back(word: &str) -> String {
    match word {
        "dove" => "dov'".into(),
        "ci" => "c'".into(),
        "di" => "d'".into(),
        other => other.into(),
    }
}

/// How a verb is used in a sentence, so every sentence the model writes is
/// grammatical: "X va al mare", "X mangia il pane", "X dorme".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Frame {
    /// + a place: "va al mercato"
    Place,
    /// + food: "mangia il pane"
    Food,
    /// + a drink: "beve l'acqua"
    Drink,
    /// + a thing: "cerca la chiave"
    Thing,
    /// + "un/una" thing: "ha un libro"
    HasThing,
    /// + something to read: "legge il libro"
    Read,
    /// + a person: "chiama la madre"
    Person,
    /// + "con" a person: "parla con il padre"
    With,
    /// on its own: "dorme"
    Alone,
}

/// Verbs the story grammar can use, with how each one is used.
const VERB_FRAMES: &[(&str, &[Frame])] = &[
    ("essere", &[Frame::Place]),
    ("andare", &[Frame::Place]),
    ("tornare", &[Frame::Place]),
    ("arrivare", &[Frame::Place]),
    ("lavorare", &[Frame::Place, Frame::Alone]),
    ("restare", &[Frame::Place]),
    ("mangiare", &[Frame::Food, Frame::Alone]),
    ("cucinare", &[Frame::Food, Frame::Alone]),
    ("comprare", &[Frame::Food, Frame::Drink, Frame::Thing]),
    ("ordinare", &[Frame::Food, Frame::Drink]),
    ("bere", &[Frame::Drink]),
    ("volere", &[Frame::Food, Frame::Drink, Frame::Thing]),
    ("avere", &[Frame::HasThing]),
    ("guardare", &[Frame::Thing, Frame::Person]),
    ("cercare", &[Frame::Thing, Frame::Person]),
    ("trovare", &[Frame::Thing, Frame::Person]),
    ("prendere", &[Frame::Thing, Frame::Food, Frame::Drink]),
    ("portare", &[Frame::Thing, Frame::Food, Frame::Drink]),
    ("leggere", &[Frame::Read]),
    ("scrivere", &[Frame::Read]),
    ("chiamare", &[Frame::Person]),
    ("aspettare", &[Frame::Person]),
    ("aiutare", &[Frame::Person]),
    ("incontrare", &[Frame::Person]),
    ("salutare", &[Frame::Person]),
    ("abbracciare", &[Frame::Person]),
    ("baciare", &[Frame::Person]),
    ("amare", &[Frame::Person]),
    ("parlare", &[Frame::With, Frame::Alone]),
    ("dormire", &[Frame::Alone]),
    ("ridere", &[Frame::Alone]),
    ("cantare", &[Frame::Alone]),
    ("ballare", &[Frame::Alone]),
    ("piangere", &[Frame::Alone]),
];

/// The words a story can be built from, grouped by what they can do.
#[derive(Clone, Default, Debug)]
pub struct Cast {
    /// with their article: "la madre", "il cane"
    pub people: Vec<String>,
    pub food: Vec<String>,
    pub drinks: Vec<String>,
    pub things: Vec<String>,
    /// "un libro", "una chiave"
    pub things_indefinite: Vec<String>,
    pub reading: Vec<String>,
    /// "al mare", "a casa"
    pub places: Vec<String>,
    /// verb infinitives known
    pub verbs: Vec<String>,
    /// greetings known, as written: "Ciao!"
    pub greetings: Vec<String>,
}

fn lits(words: &[String]) -> String {
    alternatives(words)
}

/// The story grammar: every sentence is "Subject verb (object or place)",
/// optionally "… e verb …", or a greeting in quotes. The model picks which
/// words fill each slot, so it writes sense instead of word salad.
pub fn story_grammar(cast: &Cast) -> String {
    let mut vp_rules: Vec<String> = Vec::new();
    for (verb, frames) in VERB_FRAMES {
        if !cast.verbs.iter().any(|v| v == verb) {
            continue;
        }
        let form = gbnf_literal(&third_person(verb));
        for frame in *frames {
            let tail = match frame {
                Frame::Place if !cast.places.is_empty() => Some("\" \" place".to_string()),
                Frame::Food if !cast.food.is_empty() => Some("\" \" food".to_string()),
                Frame::Drink if !cast.drinks.is_empty() => Some("\" \" drink".to_string()),
                Frame::Thing if !cast.things.is_empty() => Some("\" \" thing".to_string()),
                Frame::HasThing if !cast.things_indefinite.is_empty() => Some("\" \" a-thing".to_string()),
                Frame::Read if !cast.reading.is_empty() => Some("\" \" reading".to_string()),
                Frame::Person if cast.people.len() > 1 => Some("\" \" person".to_string()),
                Frame::With if cast.people.len() > 1 => Some("\" con \" person".to_string()),
                Frame::Alone => Some(String::new()),
                _ => None,
            };
            if let Some(tail) = tail {
                vp_rules.push(if tail.is_empty() { form.clone() } else { format!("{form} {tail}") });
            }
        }
    }
    if cast.verbs.iter().any(|v| v == "stare") {
        vp_rules.push("\"sta bene\"".to_string());
    }
    let mut sentence = vec!["subj \" \" vp (\" e \" vp)? \".\"".to_string()];
    if !cast.greetings.is_empty() {
        sentence.push("subj \": «\" greet \"»\"".to_string());
    }
    let caps: Vec<String> = cast.people.iter().map(|p| capitalize(p)).collect();
    format!(
        "root ::= para (\"\\n\\n\" para){{0,3}}\n\
         para ::= sentence (\" \" sentence){{1,3}}\n\
         sentence ::= {}\n\
         vp ::= {}\n\
         subj ::= {}\n\
         person ::= {}\n\
         place ::= {}\n\
         food ::= {}\n\
         drink ::= {}\n\
         thing ::= {}\n\
         a-thing ::= {}\n\
         reading ::= {}\n\
         greet ::= {}\n",
        sentence.join(" | "),
        if vp_rules.is_empty() { "\"~\"".to_string() } else { vp_rules.join(" | ") },
        lits(&caps),
        lits(&cast.people),
        lits(&cast.places),
        lits(&cast.food),
        lits(&cast.drinks),
        lits(&cast.things),
        lits(&cast.things_indefinite),
        lits(&cast.reading),
        lits(&cast.greetings),
    )
}


/// Plan a story for the model: genre, characters, place, plan, allowed words.
/// `new_words` adds that many unknown words from the genre (or the ladder).
pub fn plan_story(conn: &Connection, genre_id: &str, options: &StoryOptions) -> std::result::Result<StoryPlan, StoryError> {
    let genre = GENRES.iter().find(|g| g.id == genre_id).unwrap_or(&GENRES[0]);
    let known = known_ids(conn).map_err(|_| StoryError::Save)?;
    let rows: Vec<(String, String, String, String)> = (|| -> Result<Vec<_>> {
        conn.prepare(
            "SELECT t.id, t.type, t.text, t.normalized FROM terms t
             ORDER BY COALESCE(t.frequency_rank, 999999)",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect()
    })()
    .map_err(|_| StoryError::Save)?;

    // known words, helpers, and the new ones asked for (genre words first)
    let mut chosen: HashSet<String> = known.clone();
    let mut extra = 0;
    for id in genre.words.iter().map(|s| s.to_string()).chain(rows.iter().map(|r| r.0.clone())) {
        if extra >= options.new_words {
            break;
        }
        if !chosen.contains(&id) && rows.iter().any(|r| r.0 == id && r.1 != "helper") {
            chosen.insert(id);
            extra += 1;
        }
    }
    let mut allowed: HashSet<String> = ELIDED.iter().map(|s| s.to_string()).collect();
    let mut listed: Vec<String> = Vec::new();
    for (id, ty, text, normalized) in &rows {
        if ty == "helper" {
            allowed.insert(normalized.to_lowercase());
        } else if chosen.contains(id) {
            for f in forms(id, text, normalized) {
                if allowed.insert(f.clone()) {
                    listed.push(f);
                }
            }
        }
    }

    // the cast: people (or animals), a place, a thing
    let noun_text = |id: &str| rows.iter().find(|r| r.0 == id).map(|r| r.2.clone());
    let mut rng = Rng(options.seed ^ 0x9a17);
    let mut people: Vec<String> = CHARACTERS.iter().filter(|c| chosen.contains(**c)).filter_map(|c| noun_text(c)).collect();
    // a few words you know are enough: the story itself brings in new A1 words
    if listed.len() < MIN_KNOWN_WORDS {
        return Err(StoryError::NotEnoughWords);
    }
    // no person or animal known yet: borrow two everyday ones (new words for you)
    if people.is_empty() {
        people = ["noun-donna", "noun-uomo"].iter().filter_map(|c| noun_text(c)).collect();
    }
    if people.is_empty() {
        people.push("la donna".into());
    }
    let hero = rng.pick(&people).cloned().unwrap_or_default();
    let friend = people.iter().find(|p| **p != hero).cloned().unwrap_or_else(|| hero.clone());
    let places: Vec<(&str, &str)> = PLACES.iter().copied().filter(|(id, _)| chosen.contains(*id)).collect();
    let place_at = match &options.topic {
        Some(t) => PLACES.iter().find(|(id, _)| id == t).map(|(_, at)| *at),
        None => rng.pick(&places).map(|(_, at)| *at),
    }
    .unwrap_or("a casa");
    // the place phrase's words must be readable too ("al", "mare" ...)
    for w in crate::library::tokenize(place_at) {
        allowed.insert(w.word);
    }
    let things: Vec<String> = THINGS.iter().filter(|c| chosen.contains(**c)).filter_map(|c| noun_text(c)).collect();
    let thing = rng.pick(&things).cloned().unwrap_or_else(|| "il libro".into());

    // what the grammar can build sentences from
    let noun = |id: &str| -> Option<Noun> {
        rows.iter().find(|r| r.0 == id).map(|r| {
            let article = r.2.split_once(' ').map(|(a, _)| a.to_string()).unwrap_or_else(|| {
                if r.2.starts_with("l'") { "l'".into() } else { String::new() }
            });
            Noun { id: id.into(), text: r.2.clone(), article, feminine: false }
        })
    };
    let gender_of = |id: &str| -> bool {
        // la/una nouns, and l' nouns the kit marks feminine
        let feminine = conn
            .query_row("SELECT COALESCE(gender, '') FROM terms WHERE id = ?1", rusqlite::params![id], |r| r.get::<_, String>(0))
            .map(|g| g == "feminine")
            .unwrap_or(false);
        feminine
    };
    let pick = |list: &[&str]| -> Vec<String> {
        list.iter().filter(|id| chosen.contains(**id)).filter_map(|id| noun_text(id)).collect()
    };
    let mut cast = Cast {
        people: people.clone(),
        food: pick(FOOD),
        drinks: pick(DRINKS),
        things: things.clone(),
        things_indefinite: THINGS
            .iter()
            .filter(|id| chosen.contains(**id))
            .filter_map(|id| noun(id).map(|mut n| {
                n.feminine = gender_of(id);
                n.indefinite()
            }))
            .collect(),
        reading: pick(READING),
        places: places.iter().map(|(_, at)| at.to_string()).collect(),
        verbs: VERB_FRAMES
            .iter()
            .map(|(v, _)| v.to_string())
            .filter(|v| chosen.contains(&format!("verb-{v}")))
            .collect(),
        greetings: GREETINGS
            .iter()
            .filter(|(id, _)| chosen.contains(*id))
            .map(|(_, g)| g.to_string())
            .collect(),
    };
    if let Some(t) = &options.topic {
        if let Some((_, at)) = PLACES.iter().find(|(id, _)| id == t) {
            if !cast.places.iter().any(|p| p == at) {
                cast.places.push(at.to_string());
            }
        }
    }
    if cast.places.is_empty() {
        cast.places.push("a casa".into());
    }
    // every word the grammar can write counts as allowed for the check
    let grammar = story_grammar(&cast);
    for group in [&cast.people, &cast.food, &cast.drinks, &cast.things, &cast.things_indefinite, &cast.reading, &cast.places, &cast.greetings] {
        for phrase in group.iter() {
            for w in crate::library::tokenize(phrase) {
                allowed.insert(w.word);
            }
        }
    }
    for v in &cast.verbs {
        allowed.insert(third_person(v));
    }
    for w in ["e", "con", "sta", "bene"] {
        allowed.insert(w.to_string());
    }
    // the template: who's in it, and what happens
    let [role_a, role_b] = genre.cast;
    let who = |role: Role, noun: &str| -> String {
        match role {
            Role::Woman => "the woman".to_string(),
            Role::Man => "the man".to_string(),
            Role::Anyone => noun.to_string(),
        }
    };
    let (label_a, label_b) = (who(role_a, &hero), who(role_b, &friend));
    let choices_a = name_choices(role_a, &hero, &mut rng, &[], 5);
    let choices_b = name_choices(role_b, &friend, &mut rng, &choices_a, 5);
    let plan = rng.pick(genre.plans).copied().unwrap_or(genre.plans[0]);
    let plan = plan
        .replace("{a}", &label_a)
        .replace("{b}", &label_b)
        .replace("{place}", place_at)
        .replace("{thing}", &thing);

    let sentences = match options.length {
        Length::Short => 6,
        Length::Longer => 12,
    };
    // the model sees the most useful words; the grammar holds all of them
    let mut word_list: Vec<String> = listed.into_iter().take(160).collect();
    word_list.sort();
    // your level: the highest level among the words you know
    let level: String = conn
        .query_row(
            "SELECT COALESCE(MAX(t.level), 'A1') FROM terms t JOIN term_progress p ON p.term_id = t.id
             WHERE p.status IN ('familiar', 'mastered') AND t.level IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "A1".to_string());
    // every name the model could pick is a name, not a word to check
    let names: HashSet<String> = NAMES_F
        .iter()
        .chain(NAMES_M.iter())
        .chain(NAMES_PET.iter())
        .map(|n| n.to_lowercase())
        .collect();
    let steps = match options.length {
        Length::Short => "one or two sentences",
        Length::Longer => "three or four sentences",
    };
    let system = String::from("You write very simple, warm little stories in Italian for beginners. \
                  Rules: use ONLY the present tense (mangia, beve, va, è), never the past. \
                  Short sentences of 4 to 8 words. Everyday words only. Every sentence must make sense: \
                  people drink coffee and water, they eat bread and pasta. Call the characters by their names. \
                  Each story has a small problem and a happy ending.\n\n\
                  Example:\n\
                  PLAN:\n\
                  1. Marco is at home and wants a coffee.\n\
                  2. There is no coffee.\n\
                  3. He goes to the bar with Sara and they drink a coffee together.\n\
                  STORY:\n\
                  Marco è a casa. Vuole un caffè. Ma non c'è il caffè! \
                  Marco chiama Sara. Vanno al bar insieme. Al bar bevono un caffè. Adesso Marco sta bene.");
    let user = format!(
        "Write a {genre} story in Italian for a learner at level {level}.\n\
         Length: about {sentences} sentences.\n\
         Characters:\n\
         - {label_a}: choose a name from {list_a}\n\
         - {label_b}: choose a name from {list_b}\n\
         Choose one name for each and use it all through the story.\n\
         Place: {place_at}.\nIdea: {plan}\n\
         Mostly use these words the learner knows: {words}.\n\
         You may add a few other simple, common {level} words.\n\
         First plan the story in English in three short steps: 1. the start (who and where), \
         2. a small problem, 3. how it ends well. Then write the story in Italian, {steps} for each step.\n\
         Answer in exactly this form:\nPLAN:\n1. …\n2. …\n3. …\nSTORY:\n(the story in Italian)\n\
         Remember: present tense only, short sentences, use the names.",
        genre = genre.name.to_lowercase(),
        words = word_list.join(", "),
        list_a = choices_a.join(", "),
        list_b = choices_b.join(", ")
    );
    // until the model has picked a name: the first character and the place
    let title = format!("{} {place_at}", capitalize(&label_a.replace("the woman", "una donna").replace("the man", "un uomo")));
    // free writing: the check afterwards keeps the story at your level
    let _ = grammar;
    // room for the plan (about 80 tokens) before the story
    Ok(StoryPlan { title, system, user, grammar: String::new(), allowed, level, names, place: place_at.to_string(), max_tokens: sentences * 22 + 120 })
}

/// Save a finished story as a generated book. Returns the book id.
pub fn save_story(root: &Path, title: &str, body: &str, seed: u64) -> std::result::Result<String, StoryError> {
    let text = format!("# {title}\n\n{}\n", body.trim());
    let book = crate::library::prepare_text(root, &text, true, title, None, "generated", &format!("{seed:x}"), None)
        .map_err(|_| StoryError::Save)?;
    // register it, and note what it adds to the Vault ("up next" words, the toast)
    match crate::store::write(|tx| {
        let report = crate::library::register_book(tx, &book)?;
        crate::vault_news::record_story(tx, &report.book_id, body)?;
        Ok(report)
    }) {
        Some(report) => Ok(report.book_id),
        None => {
            let _ = std::fs::remove_dir_all(root.join(&book.folder));
            Err(StoryError::Save)
        }
    }
}

#[cfg(test)]
mod model_tests {
    use super::*;

    fn set(words: &[&str]) -> HashSet<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn noun_and_verb_forms() {
        assert_eq!(forms("noun-acqua", "l'acqua", "acqua"), vec!["acqua"]);
        assert_eq!(forms("noun-cane", "il cane", "cane"), vec!["cane"]);
        assert_eq!(forms("verb-mangiare", "mangiare", "mangiare"), vec!["mangiare", "mangia"]);
        assert_eq!(forms("phr-come-stai", "Come stai?", "come stai"), vec!["come", "stai"]);
    }

    #[test]
    fn grammar_lists_words_and_capitals() {
        let g = grammar(&set(&["cane", "mangia", "il", "l'", "acqua"]));
        assert!(g.contains("root ::= para"));
        assert!(g.contains("\"cane\""));
        assert!(g.contains("\"Cane\""));
        assert!(g.contains("eli ::= \"l'\""));
        assert!(g.contains("eli-cap ::= \"L'\""));
    }

    #[test]
    fn check_rejects_unknown_words_and_repeats() {
        let allowed = set(&["il", "cane", "mangia", "pane", "beve", "l'", "acqua", "dorme", "è", "a", "casa"]);
        assert!(check("Il cane mangia il pane. Beve l'acqua. Il cane dorme a casa.", &allowed));
        assert!(!check("Il cane mangia la pizza. Beve l'acqua. Dorme.", &allowed));
        assert!(!check("Il cane dorme. Il cane dorme. Il cane dorme. Il cane dorme. Il cane mangia il pane. Beve l'acqua.", &allowed));
    }
}
#[cfg(test)]
mod grammar_tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> { v.iter().map(|x| x.to_string()).collect() }
    pub fn sample_cast() -> Cast {
        Cast {
            people: s(&["la madre", "il cane"]),
            food: s(&["il pane"]),
            drinks: s(&["il caffè", "l'acqua"]),
            things: s(&["la chiave"]),
            things_indefinite: s(&["una chiave"]),
            reading: s(&[]),
            places: s(&["a casa", "al mare"]),
            verbs: s(&["essere", "andare", "mangiare", "bere", "avere", "cercare", "dormire", "parlare"]),
            greetings: s(&["Ciao!", "Come stai?"]),
        }
    }
    #[test]
    fn grammar_builds_sentences_from_slots() {
        let g = story_grammar(&sample_cast());
        assert!(g.contains("subj ::= \"La madre\" | \"Il cane\""));
        assert!(g.contains("\"va\" \" \" place"));
        assert!(g.contains("\"beve\" \" \" drink"));
        assert!(g.contains("\"ha\" \" \" a-thing"));
        assert!(g.contains("\"parla\" \" con \" person"));
        assert!(g.contains("\"dorme\""));
        assert!(!g.contains("\"legge\"")); // not known
    }
}
