package chat

import (
	"context"
	"strings"
	"unicode"
)

const (
	defaultHits    = 20
	maxHits        = 50
	maxSearchWords = 16
	snippetWords   = 16
	maxStemmed     = 64 // bytes; the index keeps longer words whole
)

// SearchMessages finds messages that hold every word of the query, best match first. Archived bots are left out.
func (m *Manager) SearchMessages(ctx context.Context, req MessageSearchRequest) ([]MessageHit, error) {
	return m.store.searchMessages(ctx, req)
}

func (s *store) searchMessages(ctx context.Context, req MessageSearchRequest) ([]MessageHit, error) {
	hits := []MessageHit{}
	words := searchWords(req.Query)
	if len(words) == 0 {
		return hits, nil
	}
	limit := req.Limit
	if limit <= 0 {
		limit = defaultHits
	}
	match, loose := searchQueries(words)
	// loose also finds words that only share a stem with the last word; those must hold it as it was typed.
	rows, err := s.db.QueryContext(ctx, `SELECT m.bot_id, m.id, m.seq, m.role, m.author, m.created_at, snippet(messages_fts, 0, '', '', '…', ?)
		FROM messages_fts JOIN messages m ON m.rowid = messages_fts.rowid JOIN bots b ON b.id = m.bot_id
		WHERE messages_fts MATCH ? AND b.archived_at IS NULL AND m.call_id = '' AND (? = '' OR m.bot_id = ?)
		  AND (m.rowid IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?) OR m.text LIKE ?)
		ORDER BY bm25(messages_fts), m.created_at DESC, m.seq DESC LIMIT ?`,
		snippetWords, loose, req.BotID, req.BotID, match, "%"+words[len(words)-1]+"%", min(limit, maxHits))
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	for rows.Next() {
		var h MessageHit
		if err := rows.Scan(&h.BotID, &h.MessageID, &h.Seq, &h.Role, &h.Author, &h.At, &h.Snippet); err != nil {
			return nil, err
		}
		h.Snippet = previewText(h.Snippet, "")
		hits = append(hits, h)
	}
	return hits, rows.Err()
}

// searchWords splits a query into words of letters and digits, so nothing in it can act as search syntax.
func searchWords(query string) []string {
	words := strings.FieldsFunc(query, func(r rune) bool { return !unicode.IsLetter(r) && !unicode.IsNumber(r) && !unicode.IsMark(r) })
	out := make([]string, 0, min(len(words), maxSearchWords))
	for _, w := range words {
		if len(out) < maxSearchWords && strings.ContainsFunc(w, func(r rune) bool { return !unicode.IsMark(r) }) {
			out = append(out, w)
		}
	}
	return out
}

// searchQueries returns the FTS5 query for messages with every word, the last one possibly unfinished, and a looser one
// for an unfinished last word that is already longer than its stem: the index holds "run" for "running" and "write" for
// "writing", so "runnin" and "writin" are not the start of anything in it.
func searchQueries(words []string) (match, loose string) {
	last := words[len(words)-1]
	var before strings.Builder
	for _, w := range words[:len(words)-1] {
		before.WriteString(`"` + w + `" AND `)
	}
	start := `"` + last + `"*`
	match = before.String() + start
	if len(last) > maxStemmed {
		return match, match
	}
	before.WriteString("(" + start)
	r := []rune(last)
	for n := 2; n < len(r); n++ {
		stem := string(r[:n])
		before.WriteString(` OR "` + stem + `" OR "` + stem + `e"`)
	}
	return match, before.String() + ")"
}
