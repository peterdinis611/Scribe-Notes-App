//! Document chat + agent intent router (EN/SK) — canonical for app + MCP.

use crate::normalize::fold_text;

/// Fold for intent / slash matching: lowercase + strip common SK/CS diacritics.
pub(crate) fn fold_intent(question: &str) -> String {
    fold_text(question)
}

fn contains_any(hay: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| hay.contains(n))
}

fn intent_rules() -> &'static [(&'static str, &'static [&'static str])] {
    &[
        (
            "handoff",
            &[
                "handoff",
                "delegate",
                "pass to",
                "send to",
                "forward to",
                "posli",
                "odovzdaj",
                "predaj",
                "@organizer",
                "@meeting",
                "@librarian",
                "@proofreader",
                "@study",
                "@developer",
                "@researcher",
                "@research",
                "@general",
            ],
        ),
        (
            "files_ingest",
            &[
                "import files",
                "ingest files",
                "files to notes",
                "sandbox to library",
                "importuj subory",
                "subory do kniznice",
                "import source",
                "import code",
                "import rust",
                "import python",
                "importuj kod",
            ],
        ),
        (
            "files_answer",
            &[
                "files answer",
                "ask files",
                "sandboxed files",
                "subory sandbox",
                "files/",
                "ask codebase",
                "search code",
                "search rust",
                "search python",
                "najdi v kode",
            ],
        ),
        (
            "code_brief",
            &[
                "code brief",
                "review code",
                "review rust",
                "review python",
                "explain rust",
                "explain python",
                "explain this code",
                "code review",
                "rust code",
                "python code",
                "source code",
                "this code",
                "prezri kod",
                "analyzuj kod",
                "vysvetli rust",
                "vysvetli python",
                "vysvetli kod",
            ],
        ),
        ("summarize", &["summarize", "summary", "tlldr", "digest", "zhrn", "zhrnutie", "strucne"]),
        ("outline", &["outline", "structure", "heading", "osnova", "struktura", "nadpisy"]),
        ("keywords", &["keyword", "key word", "klucove slova"]),
        (
            "tasks",
            &[
                "task",
                "todo",
                "to-do",
                "action item",
                "checklist",
                "what should i do next",
                "ulohy",
                "otvorene ulohy",
            ],
        ),
        (
            "dates",
            &[
                "date",
                "deadline",
                "due date",
                "schedule",
                "datumy",
                "terminy",
                "this week",
                "tento tyzden",
            ],
        ),
        (
            "mentions",
            &[
                "who is mentioned",
                "people mentioned",
                "mention",
                "kto je",
                "ludia",
                "spomenut",
                "zmienky",
            ],
        ),
        ("wiki", &["wiki link", "wikilink", "backlink", "wiki odkazy", "prepojen"]),
        (
            "similar",
            &[
                "related note",
                "similar note",
                "connected note",
                "how does this note connect",
                "how does this connect",
                "suvisiace",
                "podobne poznamky",
            ],
        ),
        (
            "quotes",
            &[
                "key claim",
                "main claim",
                "klucove tvrden",
                "hlavne tvrden",
                "extract quotes",
                "pull quotes",
                "citacie",
                "citaty",
                "vyber citaty",
            ],
        ),
        ("tone", &["tone", "readability", "reading time", "ton", "citanie", "citatelnost"]),
        ("spellcheck", &["spellcheck", "spelling", "typo", "pravopis", "preklepy"]),
        ("title", &["suggest title", "suggested title", "better title", "navrhni nazov", "navrhnut nazov"]),
        (
            "questions",
            &["ask next", "follow-up question", "follow up question", "what else should i ask", "dalsie otazky"],
        ),
        ("flashcards", &["flashcard", "study card", "quiz me", "karticky", "kartick", "kviz"]),
        (
            "takeaways",
            &[
                "takeaway",
                "key point",
                "executive summary",
                "action item",
                "zavery",
                "hlavne body",
                "zhrnutie rozhodnut",
            ],
        ),
        (
            "terminology",
            &[
                "terminology",
                "term consistency",
                "inconsistent term",
                "terminologia",
                "konzistencia pojmov",
                "nekonzistent",
            ],
        ),
        (
            "style",
            &[
                "writing coach",
                "style tip",
                "clarity",
                "passive voice",
                "filler word",
                "styl",
                "jasnost",
                "trpny rod",
                "vyplnove",
            ],
        ),
        (
            "explain",
            &[
                "explain",
                "what does this mean",
                "vysvetli",
                "vysvetlenie",
                "co to znamena",
            ],
        ),
        (
            "simplify",
            &[
                "simplify",
                "simpler",
                "plain language",
                "zjednodus",
                "jednoduchsie",
            ],
        ),
        (
            "action_items",
            &[
                "action items",
                "extract actions",
                "akcne body",
                "ulohy z textu",
            ],
        ),
        (
            "glossary",
            &[
                "glossary",
                "define terms",
                "key terms",
                "slovnik",
                "pojmy",
                "definicie",
            ],
        ),
        (
            "compare_notes",
            &[
                "compare notes",
                "diff notes",
                "porovnaj poznamky",
                "porovnanie poznamok",
            ],
        ),
        (
            "meeting",
            &[
                "meeting",
                "standup",
                "retro",
                "meeting notes",
                "zapis zo stretnut",
                "porada",
                "rozhodnutia zo stretnut",
            ],
        ),
        (
            "organize",
            &[
                "organize",
                "suggest folder",
                "suggest tag",
                "zarad",
                "priecinok",
                "tagy",
                "organizuj",
            ],
        ),
        (
            "duplicates",
            &[
                "duplicate",
                "redundant",
                "near duplicate",
                "duplicit",
                "redundantn",
                "podobne subory",
            ],
        ),
        (
            "citations",
            &["citation", "cite", "source for", "citac", "zdroje", "podloz"],
        ),
        (
            "quiz",
            &[
                "outline quiz",
                "quiz from outline",
                "kviz z osnovy",
                "test z osnovy",
            ],
        ),
        (
            "revision",
            &[
                "revision",
                "what changed",
                "diff summary",
                "co sa zmenilo",
                "revizia",
                "zmeny medzi",
            ],
        ),
        (
            "rewrite",
            &["rewrite", "rephrase", "prepis", "preformuluj"],
        ),
        (
            "brief",
            &[
                "agent brief",
                "document brief",
                "full brief",
                "kompletny brief",
                "brief poznamky",
            ],
        ),
        (
            "section_summaries",
            &[
                "section summary",
                "section summaries",
                "summarize sections",
                "zhrnutie sekcii",
                "zhrn sekcie",
                "po kapitolach",
            ],
        ),
        (
            "decisions",
            &[
                "decision log",
                "extract decisions",
                "rozhodnutia",
                "log rozhodnuti",
                "co sme rozhodli",
            ],
        ),
        (
            "pii",
            &[
                "detect pii",
                "privacy scan",
                "personal data",
                "citlive udaje",
                "pii",
                "sken sukromia",
                "pred zdielanim",
            ],
        ),
        (
            "rank_tasks",
            &[
                "rank tasks",
                "prioritize tasks",
                "prioritize todos",
                "zorad ulohy",
                "priorita uloh",
                "urgent tasks",
            ],
        ),
        (
            "contradictions",
            &[
                "contradiction",
                "conflicting claims",
                "rozpory",
                "protirecenia",
                "nekonzistentne tvrdenia",
            ],
        ),
        (
            "commitments",
            &[
                "commitment",
                "commitments",
                "i will",
                "follow up",
                "zavazky",
                "sluby",
                "co som slubil",
            ],
        ),
        (
            "roadmap",
            &[
                "roadmap",
                "road map",
                "milestones",
                "product roadmap",
                "generate roadmap",
                "mapa",
                "cesta",
                "roadmapa",
                "míľniky",
                "milniky",
                "fázy",
                "fazy",
            ],
        ),
        (
            "forward_plan",
            &[
                "forward plan",
                "plan ahead",
                "next steps",
                "upcoming",
                "what's next",
                "what next",
                "next meeting",
                "agenda",
                "plan dopredu",
                "dalsie kroky",
                "nasledujuce kroky",
                "co dalej",
                "buduce kroky",
            ],
        ),
        (
            "reading_plan",
            &[
                "reading plan",
                "study plan",
                "study path",
                "plan citania",
                "studijny plan",
                "ako citat",
            ],
        ),
        (
            "note_pulse",
            &[
                "note pulse",
                "note health",
                "library pulse",
                "stav poznamky",
                "zdravie poznamky",
            ],
        ),
        (
            "grammar",
            &[
                "grammar",
                "grammar check",
                "gramatika",
                "skontroluj gramatiku",
                "grammar tips",
            ],
        ),
        (
            "mentions",
            &[
                "mentions",
                "people mentioned",
                "@mentions",
                "spomenute osoby",
                "kto je v poznamke",
                "attendees",
            ],
        ),
        (
            "open_loops",
            &[
                "open loops",
                "unfinished",
                "loose ends",
                "otvorene slucky",
                "nedokoncene",
                "co ostava",
            ],
        ),
        (
            "tone",
            &[
                "tone",
                "readability",
                "reading time",
                "sentiment",
                "citelnost",
                "ton textu",
                "nalada textu",
            ],
        ),
        (
            "title",
            &[
                "suggest title",
                "rename note",
                "better title",
                "navrhni nazov",
                "premenuj",
                "lepsi nazov",
            ],
        ),
        (
            "continuation",
            &[
                "continue writing",
                "keep writing",
                "what next sentence",
                "pokracuj v pisani",
                "dalsia veta",
            ],
        ),
        (
            "template_hints",
            &[
                "template gaps",
                "missing sections",
                "template hints",
                "chyba sekcia",
                "dopln sablonu",
            ],
        ),
        (
            "library_report",
            &[
                "library report",
                "library health",
                "report kniznice",
                "stav kniznice",
            ],
        ),
        (
            "terminology_library",
            &[
                "library terminology",
                "term variants",
                "terminologia kniznice",
                "nekonzistentne pojmy",
            ],
        ),
        (
            "research_pack",
            &[
                "research pack",
                "deep research",
                "literature review",
                "research this",
                "paper notes",
                "vyskumna sada",
                "hlboky vyskum",
                "vyskum tejto",
                "vyskum",
            ],
        ),
        (
            "translate",
            &[
                "translate",
                "translation",
                "preloz",
                "prelozit",
                "preklad",
                "do anglictiny",
                "do slovenciny",
            ],
        ),
        (
            "timeline",
            &[
                "timeline",
                "chronology",
                "chronological",
                "casova os",
                "chronologia",
            ],
        ),
        (
            "export_snippet",
            &[
                "export snippet",
                "export markdown",
                "save snippet",
                "uloz vyrezok",
                "exportuj vyrezok",
                "markdown snippet",
            ],
        ),
    ]
}

/// Map free-form questions to structured document actions when the intent is clear.
pub fn match_document_chat_intent(question: &str) -> Option<&'static str> {
    let folded = fold_intent(question);
    if folded.is_empty() {
        return None;
    }

    for (action, needles) in intent_rules() {
        if contains_any(&folded, needles) {
            return Some(*action);
        }
    }
    None
}

const AGENT_INTENT_LIMIT: usize = 3;

/// Collect up to three matching intents for the local agent tool loop (ordered by rule priority).
pub fn match_agent_intents(question: &str) -> Vec<&'static str> {
    let folded = fold_intent(question);
    if folded.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for (action, needles) in intent_rules() {
        if contains_any(&folded, needles) {
            out.push(*action);
            if out.len() >= AGENT_INTENT_LIMIT {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_english_and_slovak() {
        assert_eq!(match_document_chat_intent("Summarize this note"), Some("summarize"));
        assert_eq!(match_document_chat_intent("Aké dátumy sú v poznámke?"), Some("dates"));
        assert_eq!(match_document_chat_intent("Who is mentioned in this note?"), Some("mentions"));
        assert_eq!(
            match_document_chat_intent("How does this note connect to others?"),
            Some("similar")
        );
        assert_eq!(match_document_chat_intent("Make flashcards from this"), Some("flashcards"));
        assert_eq!(match_document_chat_intent("What are the key takeaways?"), Some("takeaways"));
        assert_eq!(
            match_document_chat_intent("Check terminology consistency"),
            Some("terminology")
        );
        assert_eq!(match_document_chat_intent("Writing coach tips please"), Some("style"));
    }

    #[test]
    fn open_questions_do_not_match() {
        assert_eq!(match_document_chat_intent("What feels odd or unclear here?"), None);
        assert_eq!(match_document_chat_intent("What is this note mainly about?"), None);
        assert_eq!(
            match_document_chat_intent("Explain the key terms in this note"),
            Some("explain")
        );
    }

    #[test]
    fn agent_collects_multiple_intents_capped_at_three() {
        let intents = match_agent_intents("Summarize this note and find related notes plus flashcards and tasks");
        assert_eq!(intents, vec!["summarize", "tasks", "similar"]);
        assert!(intents.len() <= 3);
    }

    #[test]
    fn agent_single_intent_still_works() {
        assert_eq!(match_agent_intents("Writing coach tips"), vec!["style"]);
        assert!(match_agent_intents("What is this about?").is_empty());
        assert_eq!(match_agent_intents("Deadlines this week"), vec!["dates"]);
        assert_eq!(match_agent_intents("Extract meeting notes"), vec!["meeting"]);
        assert_eq!(match_agent_intents("Find duplicate notes"), vec!["duplicates"]);
        assert_eq!(match_agent_intents("detect pii before share"), vec!["pii"]);
        assert_eq!(match_agent_intents("extract decisions"), vec!["decisions"]);
        assert_eq!(match_agent_intents("section summaries"), vec!["section_summaries"]);
        assert_eq!(match_agent_intents("rank tasks ASAP"), vec!["tasks", "rank_tasks"]);
        assert_eq!(match_agent_intents("please handoff now"), vec!["handoff"]);
        assert_eq!(match_agent_intents("ingest files from sandbox"), vec!["files_ingest"]);
        assert_eq!(match_agent_intents("plan ahead next steps"), vec!["forward_plan"]);
        assert_eq!(match_agent_intents("deep research this note"), vec!["research_pack"]);
        assert_eq!(match_agent_intents("translate this to english"), vec!["translate"]);
        assert_eq!(match_agent_intents("show the timeline"), vec!["timeline"]);
        assert_eq!(match_agent_intents("export snippet as markdown"), vec!["export_snippet"]);
        assert_eq!(match_agent_intents("@researcher cite papers"), vec!["handoff", "citations"]);
    }
}
