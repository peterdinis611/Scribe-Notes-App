from __future__ import annotations

import json
import sys
from functools import lru_cache
from collections.abc import Callable
from typing import Any

from . import __version__
from .config import (
    EMBED_CACHE_SIZE,
    MAX_EMBED_BATCH,
    MAX_REPORT_DOCUMENTS,
    MAX_TEXT_CHARS,
    get_config,
    reload_config,
)
from .debug import nlp_debug_enabled
from .embed import embed_batch, embed_batch_with_chunks, embed_text, embed_with_chunks
from .embed_backend import (
    active_backend,
    configure_backend,
    current_model_id,
    embed_backend_fallback,
    fast_available,
    quality_available,
    requested_backend,
    set_backend_change_hook,
    warmup_active_backend,
)
from .text_utils import truncate_text


class SidecarError(Exception):
    def __init__(self, message: str, code: int = -32000) -> None:
        super().__init__(message)
        self.code = code


@lru_cache(maxsize=EMBED_CACHE_SIZE)
def _cached_embed(text: str) -> tuple[float, ...]:
    return tuple(embed_text(text))


def _clear_embed_cache() -> None:
    _cached_embed.cache_clear()
    try:
        from .faiss_search import clear_faiss_cache

        clear_faiss_cache()
    except Exception:
        pass
    try:
        from .files_ai import clear_files_index_memory

        clear_files_index_memory()
    except Exception:
        pass


set_backend_change_hook(_clear_embed_cache)


def _embed_cached(text: str) -> list[float]:
    return list(_cached_embed(truncate_text(text, MAX_TEXT_CHARS)))


def _validate_text(text: str, *, field: str = "text") -> str:
    from .extras import fix_unicode

    if not isinstance(text, str):
        raise SidecarError(f"{field} must be a string")
    text = fix_unicode(text)
    if len(text) > MAX_TEXT_CHARS:
        raise SidecarError(
            f"{field} exceeds {MAX_TEXT_CHARS} characters",
            code=-32602,
        )
    return text


def _validate_documents(params: dict[str, Any]) -> list[Any]:
    documents = list(params.get("documents") or [])
    if len(documents) > MAX_REPORT_DOCUMENTS:
        raise SidecarError(
            f"documents exceeds limit ({MAX_REPORT_DOCUMENTS})",
            code=-32602,
        )
    return documents


FEATURES = [
    "embed",
    "summarize",
    "ner",
    "report",
    "tasks",
    "keywords",
    "language",
    "outline",
    "similar",
    "analyze",
    "readability",
    "duplicates",
    "title",
    "mentions",
    "sentiment",
    "dates",
    "diff",
    "template",
    "chunking",
    "chunkEmbeddings",
    "queryRewrite",
    "stemming",
    "keybert",
    "spellcheck",
    "grammarCheck",
    "generatePlaceholder",
    "suggestContinuation",
    "analyzeRevisionDiff",
    "extractFlashcards",
    "checkTerminology",
    "extractTakeaways",
    "writingCoach",
    "outlineQuiz",
    "meetingNotesPack",
    "checkTerminologyLibrary",
    "citationPack",
    "extractPaintOcr",
    "inspectImage",
    "prepareImageForOcr",
    "probeVideo",
    "extractVideoThumbnail",
    "inspectCsv",
    "csvToTiptap",
    "matrixToCsv",
    "inspectXml",
    "xmlToTiptap",
    "inspectSource",
    "sourceToTiptap",
    "codeBrief",
    "reloadConfig",
    "sectionSummaries",
    "extractDecisions",
    "extractQuotes",
    "detectPii",
    "rankTasks",
    "contradictionHints",
    "extractCommitments",
    "forwardPlan",
    "roadmap",
    "readingPlan",
    "notePulse",
    "openLoops",
    "tonePack",
    "libraryAnswer",
    "dueHints",
    "wikiSuggest",
    "organize",
    "calendarEvents",
    "answerFollowups",
    "rewriteSelection",
    "passageRerank",
    "planAgentGoal",
    "agentDocumentBrief",
    "decisionJepa",
    "llmStatus",
    "llmComplete",
    "renderUiSurface",
]


def _active_features() -> list[str]:
    from .extras import extras_feature_flags

    return FEATURES + extras_feature_flags()


def handle_request(
    request: dict[str, Any],
    *,
    progress: Callable[[dict[str, Any]], None] | None = None,
) -> dict[str, Any]:
    from .debug import debug_log, nlp_debug_enabled, timed_debug

    request_id = request.get("id")
    method = request.get("method")
    params = request.get("params") or {}
    if params is None:
        params = {}
    if not isinstance(params, dict):
        return {
            "jsonrpc": "2.0",
            "id": request_id,
            "error": {"code": -32602, "message": "params must be an object"},
        }
    if not isinstance(method, str) or not method.strip():
        return {
            "jsonrpc": "2.0",
            "id": request_id,
            "error": {"code": -32600, "message": "Invalid request"},
        }

    timer = timed_debug("rpc", method=method, id=request_id) if nlp_debug_enabled() else None
    if timer is not None:
        timer.__enter__()

    try:
        response = _handle_request_inner(request_id, method, params, progress=progress)
        if timer is not None:
            timer.__exit__(None, None, None)
        if nlp_debug_enabled() and "error" in response:
            debug_log("rpc:error-payload", method=method, error=response.get("error"))
        return response
    except Exception as error:  # noqa: BLE001
        if timer is not None:
            timer.__exit__(type(error), error, error.__traceback__)
        raise


def _handle_request_inner(
    request_id: Any,
    method: Any,
    params: dict[str, Any],
    *,
    progress: Callable[[dict[str, Any]], None] | None = None,
) -> dict[str, Any]:
    try:
        if isinstance(method, str) and method.startswith("files_"):
            from .files_ai import bind_files_api_token

            bind_files_api_token(
                str(params.get("filesApiToken") or params.get("files_api_token") or "") or None
            )
        if method == "health":
            from .extras import extras_status
            from .onnx_embed import onnx_available
            from .faiss_search import faiss_available, hnsw_available
            from .bm25_search import bm25_available
            from .spacy_ner import spacy_available
            from .argos_translate import argos_ready

            result = {
                "ok": True,
                "version": __version__,
                "model": current_model_id(),
                "embedBackend": active_backend(),
                "requestedEmbedBackend": requested_backend(),
                "embedBackendFallback": embed_backend_fallback(),
                "qualityAvailable": quality_available(),
                "fastAvailable": fast_available(),
                "onnxAvailable": onnx_available(),
                "faissAvailable": faiss_available(),
                "hnswAvailable": hnsw_available(),
                "bm25Available": bm25_available(),
                "spacyAvailable": spacy_available(),
                "argosAvailable": argos_ready(),
                "extras": extras_status(),
                "features": _active_features(),
                "debug": nlp_debug_enabled(),
                "limits": {
                    "maxTextChars": MAX_TEXT_CHARS,
                    "maxEmbedBatch": MAX_EMBED_BATCH,
                    "maxReportDocuments": MAX_REPORT_DOCUMENTS,
                    "embedCacheSize": EMBED_CACHE_SIZE,
                    "maxSourceBytes": get_config().code.max_source_bytes,
                    "maxFileBytes": get_config().files.max_file_bytes,
                    "agentToolLimit": get_config().agent.tool_limit,
                },
                "config": {
                    "path": get_config().config_path,
                    "debug": get_config().debug,
                    "embedDefaultBackend": get_config().embed.default_backend,
                    "filesApiBaseUrl": get_config().files.files_api_base_url,
                },
            }
        elif method == "reload_config":
            cfg = reload_config()
            result = {"ok": True, "config": cfg.snapshot()}
        elif method == "set_embed_backend":
            backend = str(params.get("backend") or "hash")
            configured = configure_backend(backend)
            warmed = warmup_active_backend()
            result = {
                "embedBackend": configured,
                "requestedEmbedBackend": requested_backend(),
                "embedBackendFallback": embed_backend_fallback(),
                "model": current_model_id(),
                "qualityAvailable": quality_available(),
                "fastAvailable": fast_available(),
                "warmed": warmed,
            }
        elif method == "embed":
            text = _validate_text(str(params.get("text") or ""))
            vector = _embed_cached(text)
            result = {"vector": vector, "model": current_model_id(), "dims": len(vector)}
        elif method == "embed_batch":
            raw_texts = params.get("texts") or []
            if not isinstance(raw_texts, list):
                raise SidecarError("texts must be an array", code=-32602)
            if len(raw_texts) > MAX_EMBED_BATCH:
                raise SidecarError(
                    f"texts exceeds batch limit ({MAX_EMBED_BATCH})",
                    code=-32602,
                )
            texts = [
                truncate_text(_validate_text(str(item), field="texts[]"), MAX_TEXT_CHARS)
                for item in raw_texts
            ]
            # Real MiniLM batch encode when quality is active (not N× single embeds).
            vectors = embed_batch(texts)
            dims = len(vectors[0]) if vectors else 0
            result = {"vectors": vectors, "model": current_model_id(), "dims": dims}
        elif method == "embed_with_chunks":
            text = _validate_text(str(params.get("text") or ""))
            result = embed_with_chunks(truncate_text(text, MAX_TEXT_CHARS))
        elif method == "embed_batch_with_chunks":
            raw_texts = params.get("texts") or []
            if not isinstance(raw_texts, list):
                raise SidecarError("texts must be an array", code=-32602)
            if len(raw_texts) > MAX_EMBED_BATCH:
                raise SidecarError(
                    f"texts exceeds batch limit ({MAX_EMBED_BATCH})",
                    code=-32602,
                )
            texts = [
                truncate_text(_validate_text(str(item), field="texts[]"), MAX_TEXT_CHARS)
                for item in raw_texts
            ]
            result = embed_batch_with_chunks(texts)
        elif method == "summarize":
            from .summarize import summarize_text

            text = _validate_text(str(params.get("text") or ""))
            max_sentences = max(1, min(int(params.get("maxSentences") or 4), 12))
            llm_raw = params.get("llm")
            result = summarize_text(
                text,
                max_sentences=max_sentences,
                llm=llm_raw if isinstance(llm_raw, dict) else None,
            )
        elif method == "extract_entities":
            from .ner import extract_entities

            result = extract_entities(_validate_text(str(params.get("text") or "")))
        elif method == "extract_tasks":
            from .tasks import extract_tasks

            result = extract_tasks(_validate_text(str(params.get("text") or "")))
        elif method == "extract_keywords":
            from .keybert_lite import keybert_keywords
            from .keywords import extract_keywords

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 12), 32))
            quality_keywords = keybert_keywords(text, limit=limit)
            result = quality_keywords if quality_keywords is not None else extract_keywords(
                text, limit=limit
            )
        elif method == "detect_language":
            from .language import detect_language

            result = detect_language(_validate_text(str(params.get("text") or "")))
        elif method == "extract_outline":
            from .outline import extract_outline

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 40), 80))
            result = extract_outline(text, limit=limit)
        elif method == "analyze_document":
            from .analyze import analyze_document

            text = _validate_text(str(params.get("text") or ""))
            use_cache_raw = params.get("useCache")
            use_cache = True if use_cache_raw is None else bool(use_cache_raw)
            result = analyze_document(
                text,
                keyword_limit=max(1, min(int(params.get("keywordLimit") or 12), 32)),
                outline_limit=max(1, min(int(params.get("outlineLimit") or 24), 80)),
                summary_sentences=max(1, min(int(params.get("summarySentences") or 3), 8)),
                use_cache=use_cache,
            )
        elif method == "similar_notes":
            from .similar import similar_notes

            query = _validate_text(str(params.get("text") or params.get("query") or ""))
            documents = _validate_documents(params)
            limit = max(1, min(int(params.get("limit") or 8), 32))
            result = similar_notes(query, documents, limit=limit)
        elif method == "library_report":
            from .report import library_report

            folders = params.get("folders") or []
            if not isinstance(folders, list):
                raise SidecarError("folders must be an array", code=-32602)
            if len(folders) > 500:
                raise SidecarError("folders exceeds limit (500)", code=-32602)
            result = library_report(_validate_documents(params), folders)
        elif method == "reading_stats":
            from .readability import reading_stats

            result = reading_stats(_validate_text(str(params.get("text") or "")))
        elif method == "find_duplicates":
            from .duplicates import find_duplicates

            documents = _validate_documents(params)
            limit = max(1, min(int(params.get("limit") or 20), 100))
            min_score = float(params.get("minScore") or 0.72)
            result = find_duplicates(documents, limit=limit, min_score=min_score)
        elif method == "suggest_title":
            from .title import suggest_title

            text = _validate_text(str(params.get("text") or ""))
            max_chars = max(16, min(int(params.get("maxChars") or 72), 120))
            result = suggest_title(text, max_chars=max_chars)
        elif method == "extract_mentions":
            from .mentions import extract_mentions

            result = extract_mentions(_validate_text(str(params.get("text") or "")))
        elif method == "analyze_sentiment":
            from .sentiment import analyze_sentiment

            result = analyze_sentiment(_validate_text(str(params.get("text") or "")))
        elif method == "extract_dates":
            from .dates import extract_dates

            result = extract_dates(_validate_text(str(params.get("text") or "")))
        elif method == "resolve_due_hints":
            from datetime import date as date_cls

            from .dates import resolve_due_hint

            raw_texts = params.get("texts") or []
            if not isinstance(raw_texts, list):
                raise SidecarError("texts must be an array", code=-32602)
            if len(raw_texts) > 200:
                raise SidecarError("texts exceeds limit (200)", code=-32602)
            today_raw = params.get("today")
            today = None
            if isinstance(today_raw, str) and today_raw.strip():
                try:
                    today = date_cls.fromisoformat(today_raw.strip()[:10])
                except ValueError as error:
                    raise SidecarError(f"Invalid today date: {error}", code=-32602) from error
            hints: list[str | None] = []
            for item in raw_texts:
                text = truncate_text(_validate_text(str(item), field="texts[]"), 4_000)
                hints.append(resolve_due_hint(text, today=today))
            result = {"hints": hints, "count": len(hints)}
        elif method == "library_answer":
            from .library_answer import library_answer

            question = _validate_text(
                str(params.get("question") or params.get("query") or ""),
                field="question",
            )
            passages = params.get("passages") or params.get("hits") or []
            if not isinstance(passages, list):
                raise SidecarError("passages must be an array", code=-32602)
            scope = str(params.get("scope") or "library").strip().lower()
            if scope not in {"library", "document"}:
                scope = "library"
            # Document Q&A sends a wider pool; BM25 prunes before embed rerank.
            passage_limit = 96 if scope == "document" else 40
            if len(passages) > passage_limit:
                raise SidecarError(
                    f"passages exceeds limit ({passage_limit})",
                    code=-32602,
                )
            max_sentences = max(1, min(int(params.get("maxSentences") or 4), 8))
            answer_backend_raw = params.get("answerEmbedBackend") or params.get(
                "answer_embed_backend"
            )
            answer_embed_backend = None
            if isinstance(answer_backend_raw, str) and answer_backend_raw.strip():
                answer_embed_backend = answer_backend_raw.strip().lower()
                if answer_embed_backend not in {"hash", "fast", "quality"}:
                    answer_embed_backend = None
            llm_raw = params.get("llm")
            llm_options = llm_raw if isinstance(llm_raw, dict) else None
            result = library_answer(
                question,
                passages,
                max_sentences=max_sentences,
                scope=scope,
                answer_embed_backend=answer_embed_backend,
                llm=llm_options,
                stream=bool(params.get("stream")),
                on_chunk=(
                    (lambda text: progress({"text": text})) if progress is not None else None
                ),
            )
        elif method == "suggest_wiki_links":
            from .wiki_suggest import suggest_wiki_links

            text = _validate_text(str(params.get("text") or ""))
            documents = _validate_documents(params)
            limit = max(1, min(int(params.get("limit") or 8), 12))
            exclude = params.get("excludeDocumentId") or params.get("documentId")
            exclude_id = str(exclude).strip() if exclude else None
            result = suggest_wiki_links(
                text,
                documents,
                limit=limit,
                exclude_document_id=exclude_id,
            )
        elif method == "suggest_organize":
            from .organize import suggest_organize

            text = _validate_text(str(params.get("text") or ""))
            folders = params.get("folders") or []
            if not isinstance(folders, list):
                raise SidecarError("folders must be an array", code=-32602)
            if len(folders) > 500:
                raise SidecarError("folders exceeds limit (500)", code=-32602)
            tags = params.get("tags") or []
            tag_list = [str(item) for item in tags] if isinstance(tags, list) else []
            current = params.get("currentFolderId")
            current_id = str(current).strip() if current else None
            limit = max(1, min(int(params.get("limit") or 3), 8))
            result = suggest_organize(
                text,
                folders,
                tags=tag_list,
                current_folder_id=current_id,
                limit=limit,
            )
        elif method == "extract_dates_batch":
            from datetime import date as date_cls

            from .dates import extract_dates_batch

            documents = _validate_documents(params)
            today_raw = params.get("today")
            today = None
            if isinstance(today_raw, str) and today_raw.strip():
                try:
                    today = date_cls.fromisoformat(today_raw.strip()[:10])
                except ValueError as error:
                    raise SidecarError(f"Invalid today date: {error}", code=-32602) from error
            limit_per_doc = max(1, min(int(params.get("limitPerDoc") or 12), 40))
            result = extract_dates_batch(
                documents,
                today=today,
                limit_per_doc=limit_per_doc,
            )
        elif method == "summarize_diff":
            from .diff_summary import summarize_diff

            old_text = _validate_text(str(params.get("oldText") or ""), field="oldText")
            new_text = _validate_text(str(params.get("newText") or ""), field="newText")
            max_bullets = max(1, min(int(params.get("maxBullets") or 5), 12))
            result = summarize_diff(old_text, new_text, max_bullets=max_bullets)
        elif method == "template_fill_hints":
            from .template_hints import template_fill_hints

            text = _validate_text(str(params.get("text") or ""))
            sections = params.get("expectedSections")
            expected = [str(item) for item in sections] if isinstance(sections, list) else None
            result = template_fill_hints(text, expected)
        elif method == "chunk_text":
            from .chunking import chunk_text

            text = _validate_text(str(params.get("text") or ""))
            chunks = chunk_text(
                text,
                max_chars=int(params.get("maxChars") or 1200),
                overlap=int(params.get("overlap") or 180),
                max_chunks=int(params.get("maxChunks") or 24),
            )
            result = {"chunks": chunks, "count": len(chunks)}
        elif method == "rewrite_query":
            from .scribe_ai import rewrite_query

            query = _validate_text(str(params.get("query") or params.get("text") or ""))
            max_expansions = max(0, min(int(params.get("maxExpansions") or 8), 16))
            result = rewrite_query(query, max_expansions=max_expansions)
        elif method == "plan_tools":
            from .scribe_ai import plan_tools_from_question

            question = _validate_text(str(params.get("question") or params.get("goal") or ""))
            raw_allowed = params.get("allowedTools") or params.get("allowed_tools") or []
            if isinstance(raw_allowed, str):
                allowed = [raw_allowed]
            elif isinstance(raw_allowed, list):
                allowed = [str(item) for item in raw_allowed]
            else:
                allowed = []
            limit = max(1, min(int(params.get("limit") or 4), 8))
            tools = plan_tools_from_question(question, allowed, limit=limit)
            result = {"tools": tools, "source": "python"}
        elif method == "build_prompt":
            from .scribe_ai import PromptKind, system_prompt, user_prompt

            kind_raw = str(params.get("kind") or "library_chat").strip().lower()
            kind_map = {
                "document": PromptKind.DOCUMENT_CHAT,
                "documentchat": PromptKind.DOCUMENT_CHAT,
                "document_chat": PromptKind.DOCUMENT_CHAT,
                "library": PromptKind.LIBRARY_CHAT,
                "librarychat": PromptKind.LIBRARY_CHAT,
                "library_chat": PromptKind.LIBRARY_CHAT,
                "agent": PromptKind.AGENT,
                "rewrite": PromptKind.REWRITE,
            }
            kind = kind_map.get(kind_raw)
            if kind is None:
                raise ValueError(f"unknown prompt kind: {kind_raw}")
            question = str(params.get("questionOrText") or params.get("question") or params.get("text") or "")
            language = params.get("language")
            language_value = str(language) if language else None
            budget_raw = params.get("charBudget") or params.get("char_budget")
            budget = int(budget_raw) if budget_raw is not None else None
            result = {
                "kind": kind.value,
                "system": system_prompt(kind, language_value),
                "user": user_prompt(kind, question, params.get("passages"), budget),
                "source": "python",
            }
        elif method == "spellcheck":
            from .spellcheck import spellcheck_text

            text = _validate_text(str(params.get("text") or ""))
            language = params.get("language")
            language_value = str(language).lower() if language else None
            max_issues = max(1, min(int(params.get("maxIssues") or 80), 200))
            result = spellcheck_text(text, language=language_value, max_issues=max_issues)
        elif method == "grammar_check":
            from .grammar import check_grammar

            text = _validate_text(str(params.get("text") or ""))
            raw_rules = params.get("rules") or []
            if isinstance(raw_rules, str):
                rules = [raw_rules]
            elif isinstance(raw_rules, list):
                rules = [str(item) for item in raw_rules]
            else:
                rules = []
            limit = max(1, min(int(params.get("limit") or 24), 40))
            result = check_grammar(text, rules=rules, limit=limit)
        elif method == "generate_placeholder":
            from .placeholder import generate_placeholder

            unit = str(params.get("unit") or "paragraphs")
            count = int(params.get("count") or 3)
            language = params.get("language")
            language_value = str(language) if language else "la"
            start_with_classic = bool(
                params.get("startWithClassic", params.get("startWithLorem", True))
            )
            seed = params.get("seed")
            seed_value = int(seed) if seed is not None else None
            result = generate_placeholder(
                unit=unit,
                count=count,
                language=language_value,
                start_with_classic=start_with_classic,
                seed=seed_value,
            )
        elif method == "rewrite_selection":
            from .rewrite import rewrite_selection

            text = _validate_text(str(params.get("text") or ""))
            mode = str(params.get("mode") or "rephrase_professional")
            custom_instruction = params.get("customInstruction")
            custom_value = str(custom_instruction) if custom_instruction else None
            llm_raw = params.get("llm")
            llm_options = llm_raw if isinstance(llm_raw, dict) else None
            result = rewrite_selection(
                text,
                mode=mode,
                custom_instruction=custom_value,
                llm=llm_options,
            )
        elif method == "llm_status":
            from .llm import llm_status

            result = llm_status(
                base_url=str(params.get("baseUrl") or params.get("base_url") or "") or None,
                model=str(params.get("model") or "") or None,
                provider=str(params.get("provider") or "") or None,
            )
        elif method == "llm_complete":
            from .llm import llm_complete

            prompt = _validate_text(str(params.get("prompt") or ""), field="prompt")
            system = params.get("system")
            system_value = str(system) if system else None
            temperature = float(params.get("temperature") or 0.2)
            max_tokens = max(64, min(int(params.get("maxTokens") or 1024), 4096))
            want_stream = bool(params.get("stream")) and progress is not None
            result = llm_complete(
                prompt=prompt,
                system=system_value,
                base_url=str(params.get("baseUrl") or params.get("base_url") or "") or None,
                model=str(params.get("model") or "") or None,
                provider=str(params.get("provider") or "") or None,
                temperature=temperature,
                max_tokens=max_tokens,
                stream=want_stream,
                on_chunk=(lambda text: progress({"text": text})) if want_stream else None,
            )
        elif method == "suggest_continuation":
            from .continuation import suggest_continuation

            prefix = str(params.get("prefix") or "")
            if len(prefix) > 8_000:
                raise SidecarError("prefix exceeds limit", code=-32602)
            corpus_raw = params.get("corpus") or []
            if not isinstance(corpus_raw, list):
                raise SidecarError("corpus must be an array of strings", code=-32602)
            corpus = [str(item) for item in corpus_raw[:80]]
            max_suggestions = max(1, min(int(params.get("maxSuggestions") or 3), 5))
            max_tokens = max(1, min(int(params.get("maxTokens") or 16), 32))
            result = suggest_continuation(
                prefix,
                corpus=corpus,
                max_suggestions=max_suggestions,
                max_tokens=max_tokens,
            )
        elif method == "analyze_revision_diff":
            from .revision_ai import analyze_revision_diff

            old_text = str(params.get("oldText") or "")
            new_text = str(params.get("newText") or "")
            if len(old_text) > 400_000 or len(new_text) > 400_000:
                raise SidecarError("diff text exceeds limit", code=-32602)
            max_bullets = max(1, min(int(params.get("maxBullets") or 6), 12))
            language = params.get("language")
            language_value = str(language).lower() if language else None
            result = analyze_revision_diff(
                old_text,
                new_text,
                max_bullets=max_bullets,
                language=language_value,
            )
        elif method == "extract_flashcards":
            from .flashcards import extract_flashcards

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 12), 40))
            include_cloze = bool(params.get("includeCloze", True))
            result = extract_flashcards(text, limit=limit, include_cloze=include_cloze)
        elif method == "check_terminology":
            from .terminology import check_terminology

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 12), 30))
            result = check_terminology(text, limit=limit)
        elif method == "extract_takeaways":
            from .takeaways import extract_takeaways

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 8), 20))
            result = extract_takeaways(text, limit=limit)
        elif method == "writing_coach":
            from .writing_coach import writing_coach

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 12), 30))
            llm_raw = params.get("llm")
            llm_options = llm_raw if isinstance(llm_raw, dict) else None
            result = writing_coach(text, limit=limit, llm=llm_options)
        elif method == "outline_quiz":
            from .outline_quiz import outline_quiz

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 12), 40))
            result = outline_quiz(text, limit=limit)
        elif method == "meeting_notes_pack":
            from .meeting_notes import meeting_notes_pack

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 12), 30))
            result = meeting_notes_pack(text, limit=limit)
        elif method == "plan_agent_goal":
            from .agent_plan import plan_agent_goal

            goal = str(params.get("goal") or params.get("question") or "")
            scope = str(params.get("scope") or "document")
            max_tools = max(1, min(int(params.get("maxTools") or params.get("max_tools") or 3), 6))
            llm_raw = params.get("llm")
            llm_options = llm_raw if isinstance(llm_raw, dict) else None
            role_raw = params.get("role") or params.get("roleId") or params.get("agentId")
            role = str(role_raw).strip() if role_raw else None
            context_raw = params.get("context") or params.get("notePulse") or params.get("documentHint")
            context = str(context_raw).strip() if context_raw else None
            allowed_raw = params.get("allowedTools") or params.get("allowed_tools")
            allowed_tools = (
                [str(item) for item in allowed_raw]
                if isinstance(allowed_raw, list)
                else None
            )
            handoffs_raw = params.get("handoffs") or params.get("pendingHandoffs")
            handoffs = (
                [str(item) for item in handoffs_raw if str(item).strip()]
                if isinstance(handoffs_raw, list)
                else None
            )
            feedback_raw = params.get("feedbackTools") or params.get("feedback_tools")
            feedback_tools: list[list[str]] | None = None
            if isinstance(feedback_raw, list):
                feedback_tools = []
                for row in feedback_raw[:24]:
                    if isinstance(row, list):
                        feedback_tools.append([str(item) for item in row if str(item).strip()])
                    elif isinstance(row, str) and row.strip():
                        feedback_tools.append([row.strip()])
            result = plan_agent_goal(
                goal,
                scope=scope,
                max_tools=max_tools,
                llm=llm_options,
                role=role,
                context=context,
                allowed_tools=allowed_tools,
                handoffs=handoffs,
                feedback_tools=feedback_tools,
            )
        elif method == "agent_document_brief":
            from .agent_plan import agent_document_brief

            text = _validate_text(str(params.get("text") or ""))
            goal = str(params.get("goal") or params.get("question") or "")
            tools_raw = params.get("tools")
            tools = [str(item) for item in tools_raw] if isinstance(tools_raw, list) else None
            limit = max(1, min(int(params.get("limit") or 8), 20))
            result = agent_document_brief(text, goal=goal, tools=tools, limit=limit)
        elif method == "check_terminology_library":
            from .terminology_library import check_terminology_library

            documents = params.get("documents") or []
            if not isinstance(documents, list):
                raise SidecarError("documents must be an array", code=-32602)
            if len(documents) > 80:
                raise SidecarError("documents exceeds limit", code=-32602)
            limit = max(1, min(int(params.get("limit") or 16), 40))
            result = check_terminology_library(documents, limit=limit)
        elif method == "citation_pack":
            from .citation_pack import citation_pack

            claim = str(params.get("claim") or params.get("question") or "")
            documents = params.get("documents") or []
            if not isinstance(documents, list):
                raise SidecarError("documents must be an array", code=-32602)
            if len(documents) > 80:
                raise SidecarError("documents exceeds limit", code=-32602)
            limit = max(1, min(int(params.get("limit") or 8), 20))
            result = citation_pack(claim, documents, limit=limit)
        elif method == "files_list":
            from .files_ai import FilesApiOfflineError, files_list

            try:
                result = files_list(
                    str(params.get("path") or ""),
                    base_url=str(params.get("baseUrl") or params.get("base_url") or "") or None,
                    recursive=bool(params.get("recursive")),
                )
            except FilesApiOfflineError as exc:
                raise SidecarError(str(exc), code=-32020) from exc
        elif method == "files_read_text":
            from .files_ai import FilesApiOfflineError, files_read_text

            try:
                result = files_read_text(
                    str(params.get("path") or ""),
                    base_url=str(params.get("baseUrl") or params.get("base_url") or "") or None,
                )
            except FilesApiOfflineError as exc:
                raise SidecarError(str(exc), code=-32020) from exc
        elif method == "files_search":
            from .files_ai import FilesApiOfflineError, files_search

            try:
                result = files_search(
                    str(params.get("query") or ""),
                    path=str(params.get("path") or ""),
                    glob=str(params.get("glob") or "") or None,
                    limit=max(1, min(int(params.get("limit") or 40), 100)),
                    base_url=str(params.get("baseUrl") or params.get("base_url") or "") or None,
                )
            except FilesApiOfflineError as exc:
                raise SidecarError(str(exc), code=-32020) from exc
        elif method == "files_summarize":
            from .files_ai import FilesApiOfflineError, files_summarize

            try:
                result = files_summarize(
                    str(params.get("path") or ""),
                    base_url=str(params.get("baseUrl") or params.get("base_url") or "") or None,
                    limit=max(1, min(int(params.get("limit") or 8), 20)),
                )
            except FilesApiOfflineError as exc:
                raise SidecarError(str(exc), code=-32020) from exc
        elif method == "files_answer":
            from .files_ai import FilesApiOfflineError, files_answer

            try:
                result = files_answer(
                    str(params.get("question") or params.get("query") or ""),
                    path=str(params.get("path") or ""),
                    base_url=str(params.get("baseUrl") or params.get("base_url") or "") or None,
                    limit=max(1, min(int(params.get("limit") or 6), 12)),
                    use_index=bool(params.get("useIndex", True)),
                )
            except FilesApiOfflineError as exc:
                raise SidecarError(str(exc), code=-32020) from exc
        elif method == "transcribe_video":
            from .video_transcribe import (
                TranscribeUnavailable,
                TranscribeValidationError,
                transcribe_video,
            )

            try:
                result = transcribe_video(params if isinstance(params, dict) else {})
            except TranscribeValidationError as exc:
                raise SidecarError(str(exc), code=-32602) from exc
            except TranscribeUnavailable as exc:
                raise SidecarError(str(exc), code=-32021) from exc
            except Exception as exc:  # noqa: BLE001 — surface ASR failures to Rust
                raise SidecarError(f"transcribe_video failed: {exc}", code=-32022) from exc
        elif method == "files_index":
            from .files_ai import FilesApiOfflineError, files_index

            try:
                result = files_index(
                    str(params.get("path") or ""),
                    base_url=str(params.get("baseUrl") or params.get("base_url") or "") or None,
                    limit_files=max(1, min(int(params.get("limitFiles") or 40), 80)),
                    force=bool(params.get("force")),
                )
            except FilesApiOfflineError as exc:
                raise SidecarError(str(exc), code=-32020) from exc
        elif method == "files_index_status":
            from .files_ai import FilesApiOfflineError, files_index_status

            try:
                result = files_index_status(
                    str(params.get("path") or ""),
                    base_url=str(params.get("baseUrl") or params.get("base_url") or "") or None,
                    scan_limit=max(1, min(int(params.get("scanLimit") or 1_000), 5_000)),
                )
            except FilesApiOfflineError as exc:
                raise SidecarError(str(exc), code=-32020) from exc
        elif method == "files_similar":
            from .files_ai import FilesApiOfflineError, files_similar

            try:
                result = files_similar(
                    str(params.get("path") or ""),
                    scope=str(params.get("scope") or ""),
                    limit=max(1, min(int(params.get("limit") or 5), 20)),
                    base_url=str(params.get("baseUrl") or params.get("base_url") or "") or None,
                )
            except FilesApiOfflineError as exc:
                raise SidecarError(str(exc), code=-32020) from exc
            except ValueError as exc:
                raise SidecarError(str(exc), code=-32602) from exc
        elif method == "files_index_clear":
            from .files_ai import FilesApiOfflineError, files_index_clear

            try:
                result = files_index_clear(
                    str(params.get("path") or ""),
                    base_url=str(params.get("baseUrl") or params.get("base_url") or "") or None,
                )
            except FilesApiOfflineError as exc:
                raise SidecarError(str(exc), code=-32020) from exc
        elif method == "explain_selection":
            from .note_skills import explain_selection

            text = _validate_text(str(params.get("text") or ""))
            llm_raw = params.get("llm")
            result = explain_selection(
                text,
                llm=llm_raw if isinstance(llm_raw, dict) else None,
            )
        elif method == "simplify_text":
            from .note_skills import simplify_text

            text = _validate_text(str(params.get("text") or ""))
            llm_raw = params.get("llm")
            result = simplify_text(
                text,
                llm=llm_raw if isinstance(llm_raw, dict) else None,
            )
        elif method == "action_items":
            from .note_skills import action_items_from_text

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 12), 30))
            llm_raw = params.get("llm")
            result = action_items_from_text(
                text,
                limit=limit,
                llm=llm_raw if isinstance(llm_raw, dict) else None,
            )
        elif method == "glossary":
            from .note_skills import glossary_from_text

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 12), 40))
            llm_raw = params.get("llm")
            result = glossary_from_text(
                text,
                limit=limit,
                llm=llm_raw if isinstance(llm_raw, dict) else None,
            )
        elif method == "compare_notes":
            from .note_skills import compare_notes

            text_a = _validate_text(str(params.get("textA") or params.get("text_a") or ""))
            text_b = _validate_text(str(params.get("textB") or params.get("text_b") or ""))
            llm_raw = params.get("llm")
            result = compare_notes(
                text_a,
                text_b,
                title_a=str(params.get("titleA") or "") or None,
                title_b=str(params.get("titleB") or "") or None,
                llm=llm_raw if isinstance(llm_raw, dict) else None,
            )
        elif method == "extract_paint_ocr":
            from .paint_blocks import extract_paint_ocr

            content = params.get("contentJson") or params.get("content_json") or params.get("text") or ""
            texts = extract_paint_ocr(content if isinstance(content, (str, dict)) else str(content))
            result = {"texts": texts, "count": len(texts), "source": "python"}
        elif method == "inspect_image":
            from .image_ops import inspect_image

            result = inspect_image(params if isinstance(params, dict) else {})
        elif method == "prepare_image_for_ocr":
            from .image_ops import prepare_image_for_ocr

            result = prepare_image_for_ocr(params if isinstance(params, dict) else {})
        elif method == "probe_video":
            from .video_ops import VideoOpsUnavailable, probe_video
            from .video_transcribe import TranscribeValidationError

            try:
                result = probe_video(params if isinstance(params, dict) else {})
            except TranscribeValidationError as exc:
                raise SidecarError(str(exc), code=-32602) from exc
            except VideoOpsUnavailable as exc:
                raise SidecarError(str(exc), code=-32023) from exc
        elif method == "inspect_csv":
            from .csv_ops import CsvOpsError, inspect_csv

            try:
                result = inspect_csv(params if isinstance(params, dict) else {})
            except CsvOpsError as exc:
                return {
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "error": {"code": -32602, "message": str(exc)},
                }
        elif method == "csv_to_tiptap":
            from .csv_ops import CsvOpsError, csv_to_tiptap

            try:
                result = csv_to_tiptap(params if isinstance(params, dict) else {})
            except CsvOpsError as exc:
                return {
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "error": {"code": -32602, "message": str(exc)},
                }
        elif method == "matrix_to_csv":
            from .csv_ops import CsvOpsError, matrix_to_csv_rpc

            try:
                result = matrix_to_csv_rpc(params if isinstance(params, dict) else {})
            except CsvOpsError as exc:
                return {
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "error": {"code": -32602, "message": str(exc)},
                }
        elif method == "inspect_xml":
            from .xml_ops import XmlOpsError, inspect_xml

            try:
                result = inspect_xml(params if isinstance(params, dict) else {})
            except XmlOpsError as exc:
                return {
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "error": {"code": -32602, "message": str(exc)},
                }
        elif method == "xml_to_tiptap":
            from .xml_ops import XmlOpsError, xml_to_tiptap

            try:
                result = xml_to_tiptap(params if isinstance(params, dict) else {})
            except XmlOpsError as exc:
                return {
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "error": {"code": -32602, "message": str(exc)},
                }
        elif method == "inspect_source":
            from .code_ops import CodeOpsError, inspect_source

            try:
                result = inspect_source(params if isinstance(params, dict) else {})
            except CodeOpsError as exc:
                return {
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "error": {"code": -32602, "message": str(exc)},
                }
        elif method == "source_to_tiptap":
            from .code_ops import CodeOpsError, source_to_tiptap

            try:
                result = source_to_tiptap(params if isinstance(params, dict) else {})
            except CodeOpsError as exc:
                return {
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "error": {"code": -32602, "message": str(exc)},
                }
        elif method == "code_brief":
            from .code_ops import CodeOpsError, code_brief

            try:
                text = str(params.get("text") or "")
                language = params.get("language")
                path = params.get("path") or params.get("sourcePath")
                llm = params.get("llm") if isinstance(params.get("llm"), dict) else None
                result = code_brief(
                    text,
                    language=str(language) if isinstance(language, str) else None,
                    path=str(path) if isinstance(path, str) else None,
                    llm=llm,
                )
            except CodeOpsError as exc:
                return {
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "error": {"code": -32602, "message": str(exc)},
                }
        elif method == "extract_video_thumbnail":
            from .video_ops import VideoOpsUnavailable, extract_video_thumbnail
            from .video_transcribe import TranscribeValidationError

            try:
                result = extract_video_thumbnail(params if isinstance(params, dict) else {})
            except TranscribeValidationError as exc:
                raise SidecarError(str(exc), code=-32602) from exc
            except VideoOpsUnavailable as exc:
                raise SidecarError(str(exc), code=-32023) from exc
        elif method == "section_summaries":
            from .section_summaries import section_summaries

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 12), 40))
            max_sentences = max(1, min(int(params.get("maxSentences") or params.get("max_sentences") or 2), 4))
            result = section_summaries(text, limit=limit, max_sentences=max_sentences)
        elif method == "extract_decisions":
            from .decisions import extract_decisions

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 12), 40))
            result = extract_decisions(text, limit=limit)
        elif method == "extract_quotes":
            from .quotes import extract_quotes

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 10), 30))
            result = extract_quotes(text, limit=limit)
        elif method == "detect_pii":
            from .pii import detect_pii

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 40), 100))
            result = detect_pii(text, limit=limit)
        elif method == "rank_tasks":
            from .task_rank import rank_tasks

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 20), 50))
            result = rank_tasks(text, limit=limit)
        elif method == "contradiction_hints":
            from .contradictions import contradiction_hints

            text_a = _validate_text(str(params.get("textA") or params.get("text_a") or ""))
            text_b = _validate_text(str(params.get("textB") or params.get("text_b") or ""))
            limit = max(1, min(int(params.get("limit") or 8), 20))
            result = contradiction_hints(
                text_a,
                text_b,
                title_a=str(params.get("titleA") or "") or None,
                title_b=str(params.get("titleB") or "") or None,
                limit=limit,
            )
        elif method == "extract_commitments":
            from .commitments import extract_commitments

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 12), 40))
            result = extract_commitments(text, limit=limit)
        elif method == "forward_plan":
            from .forward_plan import forward_plan

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 12), 40))
            result = forward_plan(text, limit=limit)
        elif method == "reading_plan":
            from .reading_plan import reading_plan

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 8), 20))
            result = reading_plan(text, limit=limit)
        elif method == "roadmap":
            from .roadmap import roadmap

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 8), 16))
            result = roadmap(text, limit=limit)
        elif method == "note_pulse":
            from .note_pulse import note_pulse

            text = _validate_text(str(params.get("text") or ""))
            result = note_pulse(text)
        elif method == "open_loops":
            from .open_loops import open_loops

            text = _validate_text(str(params.get("text") or ""))
            limit = max(1, min(int(params.get("limit") or 16), 40))
            result = open_loops(text, limit=limit)
        elif method == "tone_pack":
            from .tone import tone_pack

            text = _validate_text(str(params.get("text") or ""))
            result = tone_pack(text)
        elif method == "passage_rerank":
            from .rerank import rerank_passages

            query = str(params.get("query") or params.get("question") or "")
            passages_raw = params.get("passages")
            if not isinstance(passages_raw, list):
                raise SidecarError("passages must be an array", code=-32602)
            passages = [item for item in passages_raw if isinstance(item, dict)]
            limit = max(1, min(int(params.get("limit") or 12), 40))
            backend = params.get("embedBackend") or params.get("embed_backend")
            ranked = rerank_passages(
                query,
                passages,
                limit=limit,
                embed_backend=str(backend) if backend else None,
            )
            result = {"passages": ranked, "count": len(ranked), "query": query}
        elif method == "answer_followups":
            from .library_answer import suggest_followups

            question = str(params.get("question") or params.get("query") or "")
            sentences_raw = params.get("sentences") or []
            passages_raw = params.get("passages") or []
            if not isinstance(sentences_raw, list):
                raise SidecarError("sentences must be an array", code=-32602)
            if not isinstance(passages_raw, list):
                raise SidecarError("passages must be an array", code=-32602)
            sentences = [str(item) for item in sentences_raw if str(item).strip()]
            passages = [item for item in passages_raw if isinstance(item, dict)]
            scope = str(params.get("scope") or "library")
            intent = params.get("intent")
            limit = max(1, min(int(params.get("limit") or 6), 8))
            followups = suggest_followups(
                question,
                sentences,
                passages,  # type: ignore[arg-type]
                scope=scope,
                intent=str(intent) if intent else None,
                limit=limit,
            )
            result = {
                "followups": followups,
                "count": len(followups),
                "scope": scope,
            }
        elif method == "render_ui_surface":
            from .ui_html import render_ui_surface

            surface = str(params.get("surface") or params.get("id") or "whats-new")
            strings_raw = params.get("strings") or {}
            if strings_raw is not None and not isinstance(strings_raw, dict):
                raise SidecarError("strings must be an object", code=-32602)
            docs_topics = params.get("docsTopics") or params.get("docs_topics")
            docs_groups_raw = params.get("docsGroups") or params.get("docs_groups")
            docs_groups = None
            if isinstance(docs_groups_raw, list):
                parsed_groups: list[tuple[str, list[str]]] = []
                for entry in docs_groups_raw:
                    if isinstance(entry, (list, tuple)) and len(entry) >= 2:
                        parsed_groups.append(
                            (str(entry[0]), [str(t) for t in entry[1]])
                        )
                    elif isinstance(entry, dict):
                        parsed_groups.append(
                            (
                                str(entry.get("id") or ""),
                                [str(t) for t in (entry.get("topics") or [])],
                            )
                        )
                docs_groups = parsed_groups or None
            result = render_ui_surface(
                surface,
                strings=strings_raw if isinstance(strings_raw, dict) else {},
                version=str(params.get("version") or "3.9.0"),
                short_version=str(params.get("shortVersion") or params.get("short_version") or "")
                or None,
                recent=params.get("recent") if isinstance(params.get("recent"), list) else None,
                docs_topics=docs_topics if isinstance(docs_topics, list) else None,
                docs_groups=docs_groups,
                full_document=bool(params.get("fullDocument", params.get("full_document", True))),
                fragment_only=bool(params.get("fragment") or params.get("fragmentOnly")),
            )
        else:
            return {
                "jsonrpc": "2.0",
                "id": request_id,
                "error": {"code": -32601, "message": f"Unknown method: {method}"},
            }

        return {"jsonrpc": "2.0", "id": request_id, "result": result}
    except SidecarError as error:
        return {
            "jsonrpc": "2.0",
            "id": request_id,
            "error": {"code": error.code, "message": str(error)},
        }
    except Exception as error:  # noqa: BLE001
        return {
            "jsonrpc": "2.0",
            "id": request_id,
            "error": {"code": -32000, "message": str(error)},
        }


def _maybe_warmup_on_start() -> None:
    """Eager-load ONNX / Model2Vec when env selects a non-hash backend."""
    import os

    flag = os.environ.get("SCRIBE_EMBED_WARMUP", "").strip().lower()
    if flag in {"0", "false", "no", "off"}:
        return
    # Default: warm when backend is already quality/fast (env or prior configure).
    if active_backend() in {"quality", "fast"} or flag in {"1", "true", "yes", "on"}:
        warmup_active_backend()


MAX_RPC_LINE_BYTES = 8 * 1024 * 1024


def _write_rpc(payload: dict[str, Any]) -> None:
    sys.stdout.write(json.dumps(payload, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def read_bounded_rpc_line(stream: Any, max_bytes: int = MAX_RPC_LINE_BYTES) -> str | None:
    """Read one stdin line without buffering more than ``max_bytes`` + 1.

    Returns None on EOF. Raises OverflowError when the line exceeds the cap
    after draining the remainder so the next request stays aligned.
    """
    raw = stream.readline(max_bytes + 1)
    if not raw:
        return None
    newline = "\n" if isinstance(raw, str) else b"\n"
    overflow = len(raw) > max_bytes
    if overflow:
        while True:
            extra = stream.readline(max_bytes + 1)
            if not extra or extra.endswith(newline):
                break
        raise OverflowError("Request exceeds size limit")
    if isinstance(raw, bytes):
        return raw.decode("utf-8", errors="replace")
    return raw


def run_stdio_server() -> None:
    _maybe_warmup_on_start()
    stdin = getattr(sys.stdin, "buffer", sys.stdin)
    while True:
        try:
            line = read_bounded_rpc_line(stdin)
        except OverflowError:
            _write_rpc(
                {
                    "jsonrpc": "2.0",
                    "id": None,
                    "error": {"code": -32600, "message": "Request exceeds size limit"},
                }
            )
            continue
        if line is None:
            break
        line = line.strip()
        if not line:
            continue
        try:
            request = json.loads(line)
        except json.JSONDecodeError as error:
            _write_rpc(
                {
                    "jsonrpc": "2.0",
                    "id": None,
                    "error": {"code": -32700, "message": f"Parse error: {error}"},
                }
            )
            continue

        if not isinstance(request, dict):
            _write_rpc(
                {
                    "jsonrpc": "2.0",
                    "id": None,
                    "error": {"code": -32600, "message": "Invalid request"},
                }
            )
            continue

        request_id = request.get("id")

        def _progress(params: dict[str, Any], _id: Any = request_id) -> None:
            _write_rpc(
                {
                    "jsonrpc": "2.0",
                    "method": "nlp/chunk",
                    "params": {"id": _id, **params},
                }
            )

        response = handle_request(request, progress=_progress)
        _write_rpc(response)


def main() -> None:
    from .sandbox import install_sandbox_guards

    install_sandbox_guards()
    run_stdio_server()
