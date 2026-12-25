-- =====================================================================
-- Italian immersion app — SQLite schema v1
-- One database file: app-data/app.sqlite
-- Big files (audio, video, pictures, book text) live in folders; tables store their paths.
-- Every rule number lives in settings.json / economy.json, never hard-coded.
-- Times are ISO 8601 text. Dates are 'YYYY-MM-DD'.
-- =====================================================================

PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;

-- ---------------------------------------------------------------------
-- 0. Meta
-- ---------------------------------------------------------------------
CREATE TABLE meta (
  key   TEXT PRIMARY KEY,          -- 'schema_version', 'starter_kit_id', 'starter_kit_loaded_at', 'target_language'
  value TEXT NOT NULL
);

-- ---------------------------------------------------------------------
-- 1. Terms — one table for every word, phrase and idiom (the Vault)
--    One term per (normalized text, part of speech). Never duplicated.
--    type 'helper' = tiny words used everywhere (il, di, a, e, mi). Linked inside phrases,
--    never counted, never practised, no progress row, always treated as known.
-- ---------------------------------------------------------------------
CREATE TABLE terms (
  id                 TEXT PRIMARY KEY,                 -- e.g. 'noun-mare', 'verb-andare', 'phr-dov-e-il-bagno'
  type               TEXT NOT NULL CHECK (type IN ('word','phrase','idiom','helper')),
  text               TEXT NOT NULL,                    -- how it is shown: 'il mare', 'Dov''è il bagno?'
  normalized         TEXT NOT NULL,                    -- lower case, no article, no punctuation: 'mare', 'dove e il bagno'
  part_of_speech     TEXT NOT NULL CHECK (part_of_speech IN
                       ('noun','verb','adjective','adverb','pronoun','preposition','conjunction',
                        'article','interjection','numeral','phrase','unclassified')),  -- 'unclassified': not known yet (everyday list)
  level              TEXT CHECK (level IN ('A1','A2','B1','B2','C1','C2')),
  level_source       TEXT NOT NULL DEFAULT 'estimated' CHECK (level_source IN ('estimated','manual','external')),
  frequency_rank     INTEGER,
  root_term_id       TEXT REFERENCES terms(id),        -- a form points to its root: 'vado' -> 'verb-andare'
  gender             TEXT CHECK (gender IN ('masculine','feminine')),
  article            TEXT,                             -- nouns: 'il','lo','la','l''','i','gli','le'
  grammatical_number TEXT CHECK (grammatical_number IN ('singular','plural')),
  created_at         TEXT NOT NULL,
  UNIQUE (normalized, part_of_speech)
);
CREATE INDEX idx_terms_type  ON terms(type);
CREATE INDEX idx_terms_root  ON terms(root_term_id);
CREATE INDEX idx_terms_level ON terms(level);

-- Words inside a phrase or idiom, in order. Used for "unlock when every word is familiar".
CREATE TABLE term_components (
  phrase_term_id TEXT NOT NULL REFERENCES terms(id) ON DELETE CASCADE,
  position       INTEGER NOT NULL,
  word_term_id   TEXT NOT NULL REFERENCES terms(id),
  PRIMARY KEY (phrase_term_id, position)
);
CREATE INDEX idx_components_word ON term_components(word_term_id);

-- Where a term came from. A list, never a copy: a new book that uses 'mare' adds a row here.
CREATE TABLE term_sources (
  term_id     TEXT NOT NULL REFERENCES terms(id) ON DELETE CASCADE,
  source_type TEXT NOT NULL CHECK (source_type IN ('starter','book','song','video','link','phrase_pack','manual')),
  source_id   TEXT NOT NULL,                           -- 'starter-it-v1', a book id, a song id ...
  added_at    TEXT NOT NULL,
  PRIMARY KEY (term_id, source_type, source_id)
);

CREATE TABLE term_tags (
  term_id TEXT NOT NULL REFERENCES terms(id) ON DELETE CASCADE,
  tag     TEXT NOT NULL,                               -- 'cibo', 'casa', 'job-interview' ...
  PRIMARY KEY (term_id, tag)
);

-- Tap-to-understand: simple Italian sentences, pictures and clips that explain a term without English.
CREATE TABLE term_examples (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  term_id     TEXT NOT NULL REFERENCES terms(id) ON DELETE CASCADE,
  sentence_it TEXT NOT NULL,
  sound_id    TEXT REFERENCES sounds(id),
  picture_id  TEXT REFERENCES pictures(id),
  clip_id     TEXT REFERENCES clips(id),
  source      TEXT NOT NULL DEFAULT 'generated' CHECK (source IN ('generated','manual','media'))
);

-- ---------------------------------------------------------------------
-- 2. Assets — split by type from the start. Terms point to asset IDs, never to addresses.
--    location is a path under app-data/ or a full web address.
-- ---------------------------------------------------------------------
CREATE TABLE pictures (
  id            TEXT PRIMARY KEY,
  location      TEXT NOT NULL,
  location_kind TEXT NOT NULL CHECK (location_kind IN ('local','web')),
  alt_it        TEXT,
  source        TEXT,                                  -- 'generated', 'imported', a site name
  license       TEXT,
  added_at      TEXT NOT NULL
);

CREATE TABLE sounds (
  id            TEXT PRIMARY KEY,
  location      TEXT NOT NULL,
  location_kind TEXT NOT NULL CHECK (location_kind IN ('local','web')),
  kind          TEXT NOT NULL CHECK (kind IN ('term_audio','narration','song_audio','recording','slow_audio')),
  voice         TEXT,                                  -- narrator voice id from settings / shop
  duration_sec  REAL,
  added_at      TEXT NOT NULL
);

CREATE TABLE clips (                                   -- short teaching clips (not the Video library)
  id            TEXT PRIMARY KEY,
  location      TEXT NOT NULL,
  location_kind TEXT NOT NULL CHECK (location_kind IN ('local','web')),
  duration_sec  REAL,
  source        TEXT,
  added_at      TEXT NOT NULL
);

CREATE TABLE term_assets (
  term_id     TEXT NOT NULL REFERENCES terms(id) ON DELETE CASCADE,
  asset_table TEXT NOT NULL CHECK (asset_table IN ('pictures','sounds','clips')),
  asset_id    TEXT NOT NULL,
  role        TEXT NOT NULL DEFAULT 'primary' CHECK (role IN ('primary','example','slow','explainer','icon')),  -- 'icon' = small icon shown on its shelf once mastered
  PRIMARY KEY (term_id, asset_table, asset_id)
);

-- ---------------------------------------------------------------------
-- 3. Progress — the "back of the card". A summary of the diary (section 4).
--    Status only moves forward: locked -> familiar -> mastered.
-- ---------------------------------------------------------------------
CREATE TABLE term_progress (
  term_id              TEXT PRIMARY KEY REFERENCES terms(id) ON DELETE CASCADE,
  status               TEXT NOT NULL DEFAULT 'locked' CHECK (status IN ('locked','familiar','mastered')),
  understanding_points REAL NOT NULL DEFAULT 0,        -- words: 1 per hit; phrases/idioms as a chunk: 0.5 per hit
  speaking_greens      INTEGER NOT NULL DEFAULT 0,     -- green sentences containing this term
  distinct_contexts    INTEGER NOT NULL DEFAULT 0,     -- how many different practice activities gave a hit
  familiar_via         TEXT CHECK (familiar_via IN ('hits','components')),
  mastered_via         TEXT CHECK (mastered_via IN ('hits','components')),
  familiar_at          TEXT,
  mastered_at          TEXT,
  first_hit_at         TEXT,
  last_hit_at          TEXT,
  updated_at           TEXT NOT NULL
);
CREATE INDEX idx_progress_status ON term_progress(status);

-- Hits per practice activity, for the "different places" rule.
CREATE TABLE term_contexts (
  term_id  TEXT NOT NULL REFERENCES terms(id) ON DELETE CASCADE,
  activity TEXT NOT NULL,                              -- 'match','listen_tap','build_sentence','odd_one_out','story_order','memory_flip','sing'
  points   REAL NOT NULL DEFAULT 0,
  PRIMARY KEY (term_id, activity)
);

-- Guard: status can never go backwards.
CREATE TRIGGER trg_progress_no_downgrade
BEFORE UPDATE OF status ON term_progress
WHEN (CASE NEW.status WHEN 'locked' THEN 0 WHEN 'familiar' THEN 1 ELSE 2 END)
   < (CASE OLD.status WHEN 'locked' THEN 0 WHEN 'familiar' THEN 1 ELSE 2 END)
BEGIN
  SELECT RAISE(ABORT, 'term status can only move forward');
END;

-- ---------------------------------------------------------------------
-- 4. Diary — every practice moment is one row. Progress is recounted from here.
-- ---------------------------------------------------------------------
CREATE TABLE practice_sessions (
  id           TEXT PRIMARY KEY,
  started_at   TEXT NOT NULL,
  ended_at     TEXT,
  activity     TEXT NOT NULL,                          -- see enums in settings.json -> practice.activities
  mode         TEXT,
  settings_json TEXT                                   -- snapshot of mix / filters used
);

CREATE TABLE practice_events (
  id                        INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id                TEXT REFERENCES practice_sessions(id),
  term_id                   TEXT NOT NULL REFERENCES terms(id),
  activity                  TEXT NOT NULL,
  mode                      TEXT,
  track                     TEXT NOT NULL CHECK (track IN ('understanding','speaking')),
  result                    TEXT NOT NULL CHECK (result IN ('correct','incorrect','skipped','green','yellow','red')),
  points                    REAL NOT NULL DEFAULT 0,   -- points the rules gave at the time (recount may change it)
  was_new                   INTEGER NOT NULL DEFAULT 0 CHECK (was_new IN (0,1)),  -- part of the 20% new slice
  pronunciation_attempt_id  INTEGER REFERENCES pronunciation_attempts(id),
  response_ms               INTEGER,
  at                        TEXT NOT NULL
);
CREATE INDEX idx_events_term ON practice_events(term_id);
CREATE INDEX idx_events_at   ON practice_events(at);

-- Pronunciation coach: one row per sentence spoken.
CREATE TABLE pronunciation_attempts (
  id               INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id       TEXT REFERENCES practice_sessions(id),
  sentence_text    TEXT NOT NULL,
  model_reference_sound_id TEXT REFERENCES sounds(id),  -- the native audio played first
  recording_sound_id       TEXT REFERENCES sounds(id),  -- the learner's recording
  overall_score    REAL NOT NULL,                        -- 0..1
  verdict          TEXT NOT NULL CHECK (verdict IN ('green','yellow','red')),
  word_scores_json TEXT NOT NULL,                        -- [{"text":"caffè","termId":"noun-caffe","score":0.93,"verdict":"green","flags":[]}]
  pitch_curve_location TEXT,                             -- optional file for the voice-vs-native graph
  at               TEXT NOT NULL
);

CREATE TABLE pronunciation_flags (                       -- Italian trouble spots
  attempt_id INTEGER NOT NULL REFERENCES pronunciation_attempts(id) ON DELETE CASCADE,
  term_id    TEXT REFERENCES terms(id),
  flag       TEXT NOT NULL CHECK (flag IN ('double_consonant','open_closed_vowel','gli','gn','r_trill','stress','other')),
  detail     TEXT
);

-- ---------------------------------------------------------------------
-- 5. Exposure — passive hearing/seeing. NEVER counts as hits.
--    Only the priming system (songs) reads it. Practice ignores it.
-- ---------------------------------------------------------------------
CREATE TABLE exposure (
  term_id        TEXT PRIMARY KEY REFERENCES terms(id) ON DELETE CASCADE,
  times          INTEGER NOT NULL DEFAULT 0,
  first_at       TEXT,
  last_at        TEXT
);

CREATE TABLE exposure_sources (
  term_id     TEXT NOT NULL REFERENCES terms(id) ON DELETE CASCADE,
  source_type TEXT NOT NULL CHECK (source_type IN ('video','link','song','audiobook','book')),
  source_id   TEXT NOT NULL,
  times       INTEGER NOT NULL DEFAULT 0,
  last_at     TEXT,
  PRIMARY KEY (term_id, source_type, source_id)
);

-- ---------------------------------------------------------------------
-- 6. Media
-- ---------------------------------------------------------------------
CREATE TABLE story_series (
  id               TEXT PRIMARY KEY,
  title            TEXT NOT NULL,
  origin           TEXT NOT NULL CHECK (origin IN ('generated','imported')),
  level            TEXT,
  cover_picture_id TEXT REFERENCES pictures(id),
  created_at       TEXT NOT NULL
);

CREATE TABLE books (
  id                   TEXT PRIMARY KEY,
  series_id            TEXT REFERENCES story_series(id),
  title                TEXT NOT NULL,
  origin               TEXT NOT NULL CHECK (origin IN ('generated','imported','remix')),
  remix_of_book_id     TEXT REFERENCES books(id),     -- remix: same words, new story
  author               TEXT,
  level                TEXT,
  folder               TEXT NOT NULL,                 -- media/books/<id>/
  cover_picture_id     TEXT REFERENCES pictures(id),
  readiness            REAL,                          -- 0..1, share of word occurrences you know
  readiness_band       TEXT CHECK (readiness_band IN ('locked','stretch','easy')),
  readiness_updated_at TEXT,
  position             REAL NOT NULL DEFAULT 0,
  last_opened_at       TEXT,
  finished_at          TEXT,
  created_at           TEXT NOT NULL
);

CREATE TABLE chapters (
  id               TEXT PRIMARY KEY,
  book_id          TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
  number           INTEGER NOT NULL,
  title            TEXT,
  text_location    TEXT NOT NULL,                     -- media/books/<id>/chapters/01.md
  audio_sound_id   TEXT REFERENCES sounds(id),        -- audiobook version
  word_count       INTEGER,
  unlocked_at      TEXT,                              -- cliffhanger gate opened
  completed_at     TEXT,
  UNIQUE (book_id, number)
);

-- Cliffhanger gate: these terms must be familiar before the chapter opens.
CREATE TABLE chapter_unlock_terms (
  chapter_id TEXT NOT NULL REFERENCES chapters(id) ON DELETE CASCADE,
  term_id    TEXT NOT NULL REFERENCES terms(id),
  PRIMARY KEY (chapter_id, term_id)
);

-- Prep plan for a book under the readiness gate.
CREATE TABLE prep_plans (
  id                   TEXT PRIMARY KEY,
  book_id              TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
  created_at           TEXT NOT NULL,
  target_readiness     REAL NOT NULL,
  minutes_per_day      INTEGER NOT NULL,
  estimated_ready_date TEXT,
  completed_at         TEXT
);
CREATE TABLE prep_plan_terms (
  plan_id  TEXT NOT NULL REFERENCES prep_plans(id) ON DELETE CASCADE,
  term_id  TEXT NOT NULL REFERENCES terms(id),
  priority INTEGER NOT NULL,
  PRIMARY KEY (plan_id, term_id)
);

CREATE TABLE songs (
  id              TEXT PRIMARY KEY,
  title           TEXT NOT NULL,
  artist          TEXT,
  origin          TEXT NOT NULL CHECK (origin IN ('generated','imported')),
  folder          TEXT NOT NULL,                      -- media/music/<id>/
  audio_sound_id  TEXT REFERENCES sounds(id),
  lyrics_location TEXT,                               -- media/music/<id>/lyrics.json
  duration_sec    REAL,
  position_sec    REAL NOT NULL DEFAULT 0,
  times_played    INTEGER NOT NULL DEFAULT 0,
  last_played_at  TEXT,
  created_at      TEXT NOT NULL
);

-- Priming: which upcoming terms a generated song was built to warm up.
CREATE TABLE song_primed_terms (
  song_id TEXT NOT NULL REFERENCES songs(id) ON DELETE CASCADE,
  term_id TEXT NOT NULL REFERENCES terms(id),
  reason  TEXT NOT NULL CHECK (reason IN ('next_book','catalog_frequency','exposure')),
  PRIMARY KEY (song_id, term_id)
);

CREATE TABLE videos (
  id                 TEXT PRIMARY KEY,
  title              TEXT NOT NULL,
  channel            TEXT,
  origin             TEXT NOT NULL CHECK (origin IN ('generated','imported','link')),
  location           TEXT NOT NULL,                   -- file path, or the pasted web address for 'link'
  site               TEXT,                            -- for links: 'youtube.com' ...
  subtitle_location  TEXT,                            -- read in the background, never shown
  processing         TEXT NOT NULL DEFAULT 'none' CHECK (processing IN ('none','subtitles','transcribe_queued','transcribed','failed')),
  duration_sec       REAL,
  position_sec       REAL NOT NULL DEFAULT 0,
  last_watched_at    TEXT,
  finished_at        TEXT,
  created_at         TEXT NOT NULL
);

-- Which terms appear in which media, and how often. Drives readiness and priming.
CREATE TABLE media_terms (
  media_type  TEXT NOT NULL CHECK (media_type IN ('book','chapter','song','video')),
  media_id    TEXT NOT NULL,
  term_id     TEXT NOT NULL REFERENCES terms(id),
  occurrences INTEGER NOT NULL,
  PRIMARY KEY (media_type, media_id, term_id)
);
CREATE INDEX idx_media_terms_term ON media_terms(term_id);

-- ---------------------------------------------------------------------
-- 7. Generation — runs only when the learner presses Generate (or the bedtime batch).
-- ---------------------------------------------------------------------
CREATE TABLE generation_jobs (
  id                TEXT PRIMARY KEY,
  kind              TEXT NOT NULL CHECK (kind IN ('story','chapter','remix','song','video','audiobook','term_audio','term_picture','term_icon','example_sentence','lifeline_lookup')),
  params_json       TEXT NOT NULL,                    -- target terms, length, topic, series id ...
  model_key         TEXT NOT NULL,                    -- key into settings.json -> models
  runner            TEXT NOT NULL CHECK (runner IN ('local','server')),
  batch             TEXT NOT NULL DEFAULT 'now' CHECK (batch IN ('now','bedtime')),
  paid_with         TEXT NOT NULL CHECK (paid_with IN ('free_daily','stat_slot','coins','system','drop')),
  coins_spent       INTEGER NOT NULL DEFAULT 0,
  state             TEXT NOT NULL DEFAULT 'queued' CHECK (state IN ('queued','working','done','failed','cancelled')),
  output_media_type TEXT,
  output_media_id   TEXT,
  output_location   TEXT,
  error             TEXT,
  requested_at      TEXT NOT NULL,
  started_at        TEXT,
  finished_at       TEXT
);
CREATE INDEX idx_jobs_state ON generation_jobs(state);

CREATE TABLE daily_allowance (
  date                TEXT PRIMARY KEY,
  free_used           INTEGER NOT NULL DEFAULT 0,     -- one free thing per day, total
  voice_slots_used    INTEGER NOT NULL DEFAULT 0,     -- extra songs from Voice level
  reading_slots_used  INTEGER NOT NULL DEFAULT 0,     -- extra stories from Reading level
  ear_slots_used      INTEGER NOT NULL DEFAULT 0      -- extra videos from Ear level
);

-- ---------------------------------------------------------------------
-- 8. Player, stats and growth tracking
-- ---------------------------------------------------------------------
CREATE TABLE player (
  id               INTEGER PRIMARY KEY CHECK (id = 1),
  display_name     TEXT NOT NULL DEFAULT '',
  timezone         TEXT NOT NULL,
  coins            INTEGER NOT NULL DEFAULT 0 CHECK (coins >= 0),
  level            INTEGER NOT NULL DEFAULT 1,        -- overall player level (XP bar on home)
  xp               REAL NOT NULL DEFAULT 0,           -- XP inside the current level
  xp_total         REAL NOT NULL DEFAULT 0,           -- lifetime XP
  streak_days      INTEGER NOT NULL DEFAULT 0,        -- hidden; drives the daily bonus only
  longest_streak   INTEGER NOT NULL DEFAULT 0,
  last_active_date TEXT,
  created_at       TEXT NOT NULL
);

CREATE TABLE stats (
  stat       TEXT PRIMARY KEY CHECK (stat IN ('voice','reading','ear')),
  level      INTEGER NOT NULL DEFAULT 1,
  points     REAL NOT NULL DEFAULT 0,                 -- points inside the current level
  total      REAL NOT NULL DEFAULT 0,                 -- lifetime points
  updated_at TEXT NOT NULL
);

CREATE TABLE stat_events (
  id               INTEGER PRIMARY KEY AUTOINCREMENT,
  stat             TEXT NOT NULL REFERENCES stats(stat),
  points           REAL NOT NULL,
  multiplier       REAL NOT NULL DEFAULT 1,           -- daily-bonus multiplier at the time
  practice_event_id INTEGER REFERENCES practice_events(id),
  reason           TEXT NOT NULL,                     -- 'hit','green_sentence','level_up'
  at               TEXT NOT NULL
);

CREATE TABLE xp_events (                              -- every XP gain; player level is a summary of this
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  source     TEXT NOT NULL CHECK (source IN ('hit','green_sentence','sing_line','term_familiar','term_mastered','chapter_finished','can_do_unlocked','stat_level_up')),
  xp         REAL NOT NULL,
  multiplier REAL NOT NULL DEFAULT 1,                 -- daily-bonus multiplier at the time
  ref_type   TEXT,                                    -- 'practice_event','term','chapter','can_do','stat'
  ref_id     TEXT,
  at         TEXT NOT NULL
);

CREATE TABLE daily_activity (                         -- growth, not guilt
  date               TEXT PRIMARY KEY,
  practice_minutes   REAL NOT NULL DEFAULT 0,
  listening_minutes  REAL NOT NULL DEFAULT 0,
  reading_minutes    REAL NOT NULL DEFAULT 0,
  watching_minutes   REAL NOT NULL DEFAULT 0,
  practice_events    INTEGER NOT NULL DEFAULT 0,
  green_sentences    INTEGER NOT NULL DEFAULT 0,
  new_familiar       INTEGER NOT NULL DEFAULT 0,
  new_mastered       INTEGER NOT NULL DEFAULT 0
);

-- ---------------------------------------------------------------------
-- 9. Economy — items from what you learn, sold for coins, coins buy things.
-- ---------------------------------------------------------------------
CREATE TABLE inventory (
  item_kind         TEXT NOT NULL CHECK (item_kind IN ('object','scroll','energy')),  -- noun / phrase / verb
  term_id           TEXT NOT NULL REFERENCES terms(id),
  quantity          INTEGER NOT NULL DEFAULT 0 CHECK (quantity >= 0),
  first_obtained_at TEXT NOT NULL,
  PRIMARY KEY (item_kind, term_id)
);

CREATE TABLE market_prices (                          -- refreshed once a day
  date      TEXT NOT NULL,
  item_kind TEXT NOT NULL CHECK (item_kind IN ('object','scroll','energy')),
  term_id   TEXT NOT NULL,                            -- '*' = base price for the kind that day
  price     INTEGER NOT NULL CHECK (price >= 0),
  is_hot    INTEGER NOT NULL DEFAULT 0 CHECK (is_hot IN (0,1)),
  PRIMARY KEY (date, item_kind, term_id)
);

CREATE TABLE ledger (                                 -- the economy's diary
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  at         TEXT NOT NULL,
  action     TEXT NOT NULL CHECK (action IN ('drop','sell','buy','lootbox_open','lootbox_reward','levelup_reward','generation','surprise_drop','shelf_reward','lifeline','reconnect_void')),
  item_kind  TEXT,
  term_id    TEXT,
  quantity   INTEGER NOT NULL DEFAULT 0,              -- + gained, - spent
  coins_delta INTEGER NOT NULL DEFAULT 0,             -- + earned, - spent
  ref_type   TEXT,                                    -- 'practice_event','shop_item','lootbox','generation_job','stat'
  ref_id     TEXT,
  note       TEXT
);
CREATE INDEX idx_ledger_at ON ledger(at);

CREATE TABLE unlockables_owned (                      -- voices, themes, phrase packs, bonus chapters
  unlockable_id TEXT PRIMARY KEY,                     -- id from economy.json -> unlockables
  acquired_at   TEXT NOT NULL,
  via           TEXT NOT NULL CHECK (via IN ('shop','lootbox','levelup')),
  used_at       TEXT
);

-- ---------------------------------------------------------------------
-- 11. App days — the day is decided once, on the first open, and saved.
--     Closing and relaunching the app never starts a new day or re-rolls anything.
-- ---------------------------------------------------------------------
CREATE TABLE clock_guard (
  id                   INTEGER PRIMARY KEY CHECK (id = 1),
  last_seen_at         TEXT NOT NULL,                 -- latest device time ever seen; time going backwards is ignored
  current_day          TEXT,                          -- the app day in use right now
  visits_since_drop    INTEGER NOT NULL DEFAULT 0,    -- counted days with no surprise drop (drives rising odds)
  clock_warnings       INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE app_days (
  date                  TEXT PRIMARY KEY,             -- app day (local date, shifted by dayStartsAtHour)
  first_open_at         TEXT NOT NULL,
  last_open_at          TEXT NOT NULL,
  opens                 INTEGER NOT NULL DEFAULT 1,   -- relaunches only increase this
  practised             INTEGER NOT NULL DEFAULT 0 CHECK (practised IN (0,1)),
  phrase_of_day_term_id TEXT REFERENCES terms(id),    -- chosen once per day
  drop_chance           REAL,                         -- odds used for today's roll
  drop_roll             REAL,                         -- the one random number rolled today
  drop_id               INTEGER REFERENCES surprise_drops(id),
  verified              INTEGER NOT NULL DEFAULT 0 CHECK (verified IN (0,1)),  -- confirmed by network time
  voided_at             TEXT                          -- a fake future day undone on reconnect
);

-- ---------------------------------------------------------------------
-- 12. Surprise drops — bonus rewards for showing up. Walled off from learning:
--     no hits, no stat points, no mastery, never use the daily free generation.
-- ---------------------------------------------------------------------
CREATE TABLE surprise_drops (
  id                INTEGER PRIMARY KEY AUTOINCREMENT,
  day               TEXT NOT NULL REFERENCES app_days(date),
  kind              TEXT NOT NULL CHECK (kind IN ('book','chapter','song','video','items','coins')),
  amount            INTEGER,                          -- coins or item count
  payload_json      TEXT,                             -- e.g. which items, which series a chapter belongs to
  created_at        TEXT NOT NULL,
  collected_at      TEXT,                             -- tapped "Collect" on home
  generation_job_id TEXT REFERENCES generation_jobs(id),  -- media drops start a job when collected (paid_with = 'drop')
  voided_at         TEXT                              -- undone because its day was a fake future day
);

-- ---------------------------------------------------------------------
-- 13. "You can now" — real-life wins unlocked by terms
-- ---------------------------------------------------------------------
CREATE TABLE can_do (
  id          TEXT PRIMARY KEY,
  label_key   TEXT NOT NULL,                          -- key in strings/<lang>.json, e.g. 'canDo.coffee'
  source      TEXT NOT NULL DEFAULT 'starter',
  unlocked_at TEXT,                                   -- when every required term became familiar
  seen_at     TEXT                                    -- shown on home at least once
);

CREATE TABLE can_do_terms (
  can_do_id TEXT NOT NULL REFERENCES can_do(id) ON DELETE CASCADE,
  term_id   TEXT NOT NULL REFERENCES terms(id),
  PRIMARY KEY (can_do_id, term_id)
);

-- ---------------------------------------------------------------------
-- 14. Vault shelves — the Vault opens on shelves that fill like a sticker album
-- ---------------------------------------------------------------------
CREATE TABLE shelf_themes (
  id               TEXT PRIMARY KEY,                  -- 'theme-casa'
  name             TEXT NOT NULL,                     -- Italian: 'Casa'
  kind             TEXT NOT NULL CHECK (kind IN ('theme','frequency','source','custom')),
  icon_picture_id  TEXT REFERENCES pictures(id),
  sort_order       INTEGER NOT NULL DEFAULT 0,
  created_at       TEXT NOT NULL
);

-- Each theme is split into tiers: tiny first (2 terms), then 5, 11, 20 ... (settings.rules.vault.tierSizes).
CREATE TABLE shelves (
  id                 TEXT PRIMARY KEY,                -- 'shelf-casa-t1'
  theme_id           TEXT NOT NULL REFERENCES shelf_themes(id) ON DELETE CASCADE,
  tier               INTEGER NOT NULL,                -- 1, 2, 3 ...
  unlocked_at        TEXT,                            -- tier 1 at install; next tier when this one turns gold
  completed_at       TEXT,                            -- every term mastered: the tier turns gold
  reward_claimed_at  TEXT,
  created_at         TEXT NOT NULL,
  UNIQUE (theme_id, tier)
);

CREATE TABLE shelf_terms (
  shelf_id TEXT NOT NULL REFERENCES shelves(id) ON DELETE CASCADE,
  term_id  TEXT NOT NULL REFERENCES terms(id),
  PRIMARY KEY (shelf_id, term_id)
);
CREATE INDEX idx_shelf_terms_term ON shelf_terms(term_id);

-- Links between terms, for Italian-only "describe it" search ('animale' + 'casa' -> 'il cane').
CREATE TABLE term_links (
  term_id         TEXT NOT NULL REFERENCES terms(id) ON DELETE CASCADE,
  related_term_id TEXT NOT NULL REFERENCES terms(id) ON DELETE CASCADE,
  relation        TEXT NOT NULL CHECK (relation IN ('related','is_a','part_of','used_with','opposite')),
  weight          REAL NOT NULL DEFAULT 1,
  source          TEXT NOT NULL DEFAULT 'generated' CHECK (source IN ('generated','manual','cooccurrence')),
  PRIMARY KEY (term_id, related_term_id, relation)
);

-- English lifelines: a few English look-ups a day. The English typed is kept only here; results show Italian only.
CREATE TABLE lifeline_uses (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  day             TEXT NOT NULL REFERENCES app_days(date),
  query           TEXT NOT NULL,
  result_term_ids TEXT NOT NULL,                      -- JSON array of term ids
  paid_with       TEXT NOT NULL CHECK (paid_with IN ('free_daily','coins')),
  coins_spent     INTEGER NOT NULL DEFAULT 0,
  at              TEXT NOT NULL
);

CREATE TABLE wishlist (                               -- Market: pinned shop items to work toward
  item_key    TEXT PRIMARY KEY,                       -- unlockable id, 'lootBox', 'extraGeneration.song', 'lifeline'
  pinned_at   TEXT NOT NULL,
  achieved_at TEXT
);

CREATE TABLE chat_characters (                        -- Practice > Chat
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL,                          -- 'Giulia'
  role        TEXT NOT NULL,                          -- Italian: 'barista', 'vicina di casa'
  scenario    TEXT NOT NULL,                          -- Italian: 'Al bar', 'Sul pianerottolo'
  level       TEXT,
  voice       TEXT,                                   -- narrator voice id
  picture_id  TEXT REFERENCES pictures(id),
  unlocked_at TEXT
);

CREATE TABLE chat_turns (
  id                       INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id               TEXT NOT NULL REFERENCES practice_sessions(id),
  character_id             TEXT NOT NULL REFERENCES chat_characters(id),
  turn                     INTEGER NOT NULL,
  speaker                  TEXT NOT NULL CHECK (speaker IN ('character','learner')),
  text                     TEXT NOT NULL,           -- Italian only
  sound_id                 TEXT REFERENCES sounds(id),
  pronunciation_attempt_id INTEGER REFERENCES pronunciation_attempts(id),
  made_sense               INTEGER CHECK (made_sense IN (0,1)),  -- learner answer judged a sensible reply
  at                       TEXT NOT NULL
);

CREATE TABLE graduation (                             -- the finish line on Home
  id          INTEGER PRIMARY KEY CHECK (id = 1),
  progress    REAL NOT NULL DEFAULT 0,                -- 0..1 of rules.graduation.target
  achieved_at TEXT
);

CREATE VIEW v_shelf_progress AS                       -- one row per tier
  SELECT s.id, s.theme_id, th.name, th.kind, th.sort_order, s.tier, s.unlocked_at, s.completed_at,
         COUNT(st.term_id) AS total,
         SUM(CASE WHEN p.status = 'mastered' THEN 1 ELSE 0 END) AS mastered,
         SUM(CASE WHEN p.status = 'familiar' THEN 1 ELSE 0 END) AS familiar
  FROM shelves s
  JOIN shelf_themes th ON th.id = s.theme_id
  JOIN shelf_terms st ON st.shelf_id = s.id
  JOIN term_progress p ON p.term_id = st.term_id
  GROUP BY s.id;

-- ---------------------------------------------------------------------
-- 10. Views the screens read
-- ---------------------------------------------------------------------
CREATE VIEW v_unique_words AS                         -- the unique word counter (helpers excluded)
  SELECT t.normalized AS word, t.part_of_speech, t.id
  FROM terms t WHERE t.type = 'word';

CREATE VIEW v_counts_by_status AS                     -- helpers have no progress row, so they never appear here
  SELECT t.type, t.part_of_speech, p.status, COUNT(*) AS n
  FROM terms t JOIN term_progress p ON p.term_id = t.id
  GROUP BY t.type, t.part_of_speech, p.status;

CREATE VIEW v_helpers AS                              -- the helpers section
  SELECT id, text, part_of_speech FROM terms WHERE type = 'helper';

CREATE VIEW v_vault_root_groups AS                    -- forms grouped under their root ('vado' under 'andare')
  SELECT COALESCE(t.root_term_id, t.id) AS root_id, COUNT(*) AS forms
  FROM terms t WHERE t.type = 'word'
  GROUP BY COALESCE(t.root_term_id, t.id);

CREATE VIEW v_inventory_value_today AS
  SELECT i.item_kind, i.term_id, i.quantity,
         COALESCE(mp.price, mb.price) AS unit_price,
         i.quantity * COALESCE(mp.price, mb.price) AS value
  FROM inventory i
  LEFT JOIN market_prices mp ON mp.item_kind = i.item_kind AND mp.term_id = i.term_id AND mp.date = date('now','localtime')
  LEFT JOIN market_prices mb ON mb.item_kind = i.item_kind AND mb.term_id = '*'       AND mb.date = date('now','localtime');
