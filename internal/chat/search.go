package chat

import (
	"context"
	"database/sql/driver"
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"

	"golang.org/x/text/unicode/norm"
	"modernc.org/sqlite"
)

const (
	defaultHits    = 20
	maxHits        = 50
	maxSearchWords = 16
	maxStemmed     = 64     // bytes; the index keeps longer words whole
	matchMark      = "\x01" // char(1) in SQL
)

func init() {
	// has_word_start(text, letters) says whether a word in text starts with letters, which foldLetters returned.
	sqlite.MustRegisterDeterministicScalarFunction("has_word_start", 2, func(_ *sqlite.FunctionContext, args []driver.Value) (driver.Value, error) {
		text, _ := args[0].(string)
		letters, _ := args[1].(string)
		return wordStart(text, letters) >= 0, nil
	})
}

// SearchMessages finds messages that hold every word of the query, best match first. Archived bots are left out.
func (m *Manager) SearchMessages(ctx context.Context, req MessageSearchRequest) ([]MessageHit, error) {
	return m.store.searchMessages(ctx, req)
}

func (s *store) searchMessages(ctx context.Context, req MessageSearchRequest) ([]MessageHit, error) {
	words := searchWords(req.Query)
	if len(words) == 0 {
		return []MessageHit{}, nil
	}
	limit := req.Limit
	if limit <= 0 {
		limit = defaultHits
	}
	limit = min(limit, maxHits)
	last := words[len(words)-1]
	typed := foldLetters(last)
	q := searchQueries(words)

	// The index holds stems, so q.start also finds "runway" for "running". A hit has the letters that were typed at the
	// start of a word, or else another form of that word. Short words have no other forms: the index holds "on" for "one".
	hits, err := s.queryHits(ctx, req.BotID, typed, `snippet(messages_fts, 0, char(1), '', '…', 16)`, limit, q.start, `(has_word_start(m.text, ?) OR (? AND m.rowid IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?)))
		ORDER BY has_word_start(m.text, ?) DESC, bm25(messages_fts), m.created_at DESC, m.seq DESC`,
		typed, utf8.RuneCountInString(last) > 3, q.whole, typed)
	if err != nil || len(hits) == limit || q.stems == "" {
		return hits, err
	}
	more, err := s.queryHits(ctx, req.BotID, typed, `''`, limit-len(hits), q.stems, `has_word_start(m.text, ?) AND m.rowid NOT IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?)
		ORDER BY m.created_at DESC, m.seq DESC`, typed, q.start)
	return append(hits, more...), err
}

// queryHits returns the messages that the FTS5 query match and the rest of the SQL query select. snippet is the SQL for
// the part of the text to show; empty to find the typed letters in the whole text.
func (s *store) queryHits(ctx context.Context, botID, typed, snippet string, limit int, match, rest string, args ...any) ([]MessageHit, error) {
	args = append([]any{match, botID, botID}, args...)
	rows, err := s.db.QueryContext(ctx, `SELECT m.bot_id, m.id, m.seq, m.role, m.author, m.created_at, m.text, `+snippet+`
		FROM messages_fts JOIN messages m ON m.rowid = messages_fts.rowid JOIN bots b ON b.id = m.bot_id
		WHERE messages_fts MATCH ? AND b.archived_at IS NULL AND m.call_id = '' AND (? = '' OR m.bot_id = ?) AND `+rest+` LIMIT ?`,
		append(args, limit)...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	hits := []MessageHit{}
	for rows.Next() {
		var h MessageHit
		var text, part string
		if err := rows.Scan(&h.BotID, &h.MessageID, &h.Seq, &h.Role, &h.Author, &h.At, &text, &part); err != nil {
			return nil, err
		}
		h.Snippet = matchSnippet(text, part, typed)
		hits = append(hits, h)
	}
	return hits, rows.Err()
}

// searchWords splits a query into words of letters and digits, so nothing in it can act as search syntax.
func searchWords(query string) []string {
	words := strings.FieldsFunc(query, func(r rune) bool { return !inWord(r) })
	out := make([]string, 0, min(len(words), maxSearchWords))
	for _, w := range words {
		if len(out) < maxSearchWords && strings.ContainsFunc(w, func(r rune) bool { return !unicode.IsMark(r) }) {
			out = append(out, w)
		}
	}
	return out
}

func inWord(r rune) bool { return unicode.IsLetter(r) || unicode.IsNumber(r) || unicode.IsMark(r) }

// ftsQueries are the FTS5 queries for messages with every word of a search. They differ in the last word.
type ftsQueries struct {
	start string // words that begin like its stem
	whole string // words with the same stem
	// stems finds an unfinished word that is already longer than its stem: the index holds "run" for "running" and
	// "write" for "writing", so "runnin" and "writin" are not the start of anything in it. Empty when there are none.
	stems string
}

func searchQueries(words []string) ftsQueries {
	last := words[len(words)-1]
	var before strings.Builder
	for _, w := range words[:len(words)-1] {
		before.WriteString(`"` + w + `" AND `)
	}
	q := ftsQueries{start: before.String() + `"` + last + `"*`, whole: before.String() + `"` + last + `"`}
	if r := []rune(last); len(r) > 2 && len(last) <= maxStemmed {
		stems := make([]string, 0, 2*len(r))
		for n := 2; n < len(r); n++ {
			stems = append(stems, `"`+string(r[:n])+`"`, `"`+string(r[:n])+`e"`)
		}
		q.stems = before.String() + "(" + strings.Join(stems, " OR ") + ")"
	}
	return q
}

// foldLetters returns a word without its marks and letter case, as the index compares words.
func foldLetters(word string) string {
	var b strings.Builder
	for _, r := range word {
		if !unicode.IsMark(r) {
			b.WriteRune(foldLetter(r))
		}
	}
	return b.String()
}

func foldLetter(r rune) rune {
	if r < utf8.RuneSelf {
		return unicode.ToUpper(r)
	}
	if d := norm.NFD.PropertiesString(string(r)).Decomposition(); len(d) > 0 {
		r, _ = utf8.DecodeRune(d)
	}
	low := r
	for f := unicode.SimpleFold(r); f != r; f = unicode.SimpleFold(f) {
		low = min(low, f)
	}
	return low
}

// wordStart returns the position of the first word in text that starts with letters (from foldLetters), or -1.
func wordStart(text, letters string) int {
	start, rest := -1, "" // of the current word: its position, and the letters it still needs
	for i, r := range text {
		if !inWord(r) {
			start = -1
			continue
		}
		if start < 0 {
			start, rest = i, letters
		}
		if rest == "" || unicode.IsMark(r) {
			continue
		}
		want, n := utf8.DecodeRuneInString(rest)
		if foldLetter(r) != want {
			rest = "" // not this word
		} else if rest = rest[n:]; rest == "" {
			return start
		}
	}
	return -1
}

// matchSnippet returns one line of at most previewRunes around the match: the typed letters in the snippet that FTS5
// chose, else in the whole text, else the first match that FTS5 marked.
func matchSnippet(text, snippet, typed string) string {
	at := wordStart(snippet, typed)
	if at < 0 {
		if at = wordStart(text, typed); at >= 0 {
			snippet = text
		} else {
			at = max(strings.Index(snippet, matchMark), 0)
		}
	}
	before, after := joinSpace(snippet[:at]), joinSpace(snippet[at:])
	room := previewRunes - min(len(after), previewRunes*2/3)
	if len(before) > room {
		before = before[len(before)-room+1:]
		before = slices.Insert(before[slices.Index(before, ' ')+1:], 0, '…')
	}
	if room = previewRunes - len(before); len(after) > room {
		after = append(after[:room-1], '…')
	}
	return strings.TrimSpace(string(before) + string(after))
}

// joinSpace drops match marks and joins white space, also at the ends, into single spaces.
func joinSpace(s string) []rune {
	out := make([]rune, 0, len(s))
	for _, r := range strings.ReplaceAll(s, matchMark, "") {
		if !unicode.IsSpace(r) {
			out = append(out, r)
		} else if len(out) == 0 || out[len(out)-1] != ' ' {
			out = append(out, ' ')
		}
	}
	return out
}
