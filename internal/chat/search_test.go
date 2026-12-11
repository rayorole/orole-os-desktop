package chat

import (
	"context"
	"errors"
	"fmt"
	"slices"
	"strings"
	"testing"
	"time"
	"unicode/utf8"
)

// say stores a complete message and moves the clock on, so that later messages are newer.
func (e *env) say(botID, text string, mods ...func(*Message)) Message {
	e.t.Helper()
	m := Message{ID: newID(), BotID: botID, Role: "user", Author: "user", Status: StatusComplete, CreatedAt: e.clock().UnixMilli(),
		Parts: []MsgPart{{Type: PartText, Text: text}}}
	for _, mod := range mods {
		mod(&m)
	}
	if err := e.m.store.insertMessage(context.Background(), &m); err != nil {
		e.t.Fatal(err)
	}
	e.advance(time.Second)
	return m
}

func (e *env) search(req MessageSearchRequest) []MessageHit {
	e.t.Helper()
	hits, err := e.m.SearchMessages(context.Background(), req)
	if err != nil {
		e.t.Fatalf("search %q: %v", req.Query, err)
	}
	if hits == nil {
		e.t.Fatalf("search %q returned a nil list", req.Query)
	}
	return hits
}

// found searches all bots and returns the ids of the hits in order.
func (e *env) found(query string) []string {
	e.t.Helper()
	ids := []string{}
	for _, h := range e.search(MessageSearchRequest{Query: query}) {
		ids = append(ids, h.MessageID)
	}
	return ids
}

func TestSearchReturnsWhereAMessageIs(t *testing.T) {
	e := newEnv(t, nil)
	ada, grace := e.bot("Ada"), e.bot("Grace")
	e.say(ada.ID, "Something else")
	m := e.say(ada.ID, strings.Repeat("Before it. ", 40)+"The invoice\n\nis due on Friday."+strings.Repeat(" After it.", 40), func(m *Message) {
		m.Role, m.Author = "assistant", "bot:"+grace.ID
	})
	other := e.say(grace.ID, "Another invoice")

	hits := e.search(MessageSearchRequest{Query: "invoice friday", BotID: ada.ID})
	if len(hits) != 1 {
		t.Fatalf("hits: %+v", hits)
	}
	h := hits[0]
	if h.BotID != ada.ID || h.MessageID != m.ID || h.Seq != m.Seq || h.Role != "assistant" || h.Author != "bot:"+grace.ID || h.At != m.CreatedAt {
		t.Fatalf("hit: %+v, want message %+v", h, m)
	}
	if !strings.Contains(h.Snippet, "The invoice is due on Friday.") || utf8.RuneCountInString(h.Snippet) > previewRunes {
		t.Fatalf("the snippet must be one short line around the match: %q", h.Snippet)
	}
	if got := e.found("invoice"); len(got) != 2 || !slices.Contains(got, other.ID) {
		t.Fatalf("without a bot every bot is searched: %v", got)
	}
	if hits := e.search(MessageSearchRequest{Query: "invoice", BotID: grace.ID}); len(hits) != 1 || hits[0].MessageID != other.ID {
		t.Fatalf("with a bot only that bot is searched: %+v", hits)
	}
}

func TestSearchNeedsEveryWordAndMatchesWhileTyping(t *testing.T) {
	e := newEnv(t, nil)
	b := e.bot("Ada")
	conf := e.say(b.ID, "The configuration of the café is written down")
	run := e.say(b.ID, "Running late")
	e.say(b.ID, "Run the writer")

	for query, want := range map[string][]string{
		"configuration cafe": {conf.ID},
		"CAFÉ":               {conf.ID},
		"configuration late": {},
		"lat":                {run.ID}, // the last word may be unfinished
		"lat running":        {},       // an earlier one may not
	} {
		if got := e.found(query); !slices.Equal(got, want) {
			t.Errorf("%q found %v, want %v", query, got, want)
		}
	}
	// The index holds stems, so letters between a stem and its word must not make the hit go away.
	for word, id := range map[string]string{"configuration": conf.ID, "written": conf.ID, "running": run.ID} {
		for n := 2; n <= len(word); n++ {
			if got := e.found(word[:n]); !slices.Contains(got, id) {
				t.Errorf("typing %q lost the message at %q", word, word[:n])
			}
		}
	}
	if got := e.found("runnin"); !slices.Equal(got, []string{run.ID}) {
		t.Errorf("an unfinished word found messages without it: %v", got)
	}

	making := e.say(b.ID, "Making tea")
	if got := e.found("makin"); !slices.Equal(got, []string{making.ID}) {
		t.Errorf("makin found %v", got)
	}
}

func TestSearchShowsTheTextAroundTheMatch(t *testing.T) {
	e := newEnv(t, nil)
	b := e.bot("Ada")
	filler := strings.Repeat(" Lorem ipsum dolor sit amet.", 12)
	// Each message starts with a short word that is the beginning of the one searched for.
	for word, opening := range map[string]string{
		"tomorrow": "I went to the shop and back.",
		"inbox":    "We are in the garden.",
		"document": "Do it now.",
		"order":    "This or that.",
		"ask":      "Use it as a table.",
		"one":      "It is on the phone, on and on.",
	} {
		m := e.say(b.ID, opening+filler+" Here is the "+word+" at last."+filler)
		hits := e.search(MessageSearchRequest{Query: word})
		if len(hits) != 1 || hits[0].MessageID != m.ID || !strings.Contains(hits[0].Snippet, "Here is the "+word+" at last.") {
			t.Errorf("%q: %+v", word, hits)
		}
	}
	// What stands before the match may be far longer than the snippet.
	for name, before := range map[string]string{
		"a table":       "| " + strings.Repeat("-", 200) + " |\n| ",
		"hashes":        strings.Repeat(strings.Repeat("0a1b2c3d", 4)+" ", 8),
		"one long word": strings.Repeat("é", 300) + "-",
	} {
		m := e.say(e.bot(name).ID, before+"zebra")
		if hits := e.search(MessageSearchRequest{Query: "zebra", BotID: m.BotID}); len(hits) != 1 || !strings.HasSuffix(hits[0].Snippet, "zebra") ||
			utf8.RuneCountInString(hits[0].Snippet) > previewRunes {
			t.Errorf("after %s: %+v", name, hits)
		}
	}
	// Another form of the word is a match too, and an unfinished word is shown where it was found.
	e.say(b.ID, "Go for a run."+filler+" She organized the party."+filler)
	for _, query := range []string{"organizing", "organize", "organized", "organiz", "party organi"} {
		if hits := e.search(MessageSearchRequest{Query: query}); len(hits) != 1 || !strings.Contains(hits[0].Snippet, "She organized the party.") {
			t.Errorf("%q: %+v", query, hits)
		}
	}
	e.say(b.ID, "Go for a run."+filler+" We keep running late."+filler)
	if hits := e.search(MessageSearchRequest{Query: "runnin"}); len(hits) != 1 || !strings.Contains(hits[0].Snippet, "We keep running late.") {
		t.Errorf("runnin: %+v", hits)
	}
}

func TestSearchFindsTheTypedLettersOnlyAtTheStartOfAWord(t *testing.T) {
	e := newEnv(t, nil)
	b := e.bot("Ada")
	for query, text := range map[string]string{
		"ask":     "We use this as a task list",
		"art":     "We are at the party",
		"her":     "He is there",
		"now":     "No, I know",
		"one":     "It is on the phone",
		"running": "The runway is closed",
	} {
		e.say(b.ID, text)
		if got := e.found(query); len(got) != 0 {
			t.Errorf("%q found %q", query, text)
		}
	}
	for query, text := range map[string]string{
		"eclairag": "L’ÉCLAIRAGE est cassé",
		"éclairé":  "un jardin eclaire",
		"creme":    "cre\u0300me",
		"οδοσ":     "ΟΔΟΣ",
		"b2":       "gate (B2b)",
	} {
		m := e.say(b.ID, text)
		if got := e.found(query); !slices.Equal(got, []string{m.ID}) {
			t.Errorf("%q must find %q: %v", query, text, got)
		}
	}
}

func TestSearchPutsTheTypedWordBeforeItsOtherForms(t *testing.T) {
	e := newEnv(t, nil)
	b := e.bot("Ada")
	long := " and then a very long list of other things that have nothing to do with it at all"
	ask := e.say(b.ID, "Please ask Grace about it"+long)
	running := e.say(b.ID, "We are running"+long)
	var run Message
	for range 25 {
		e.say(b.ID, "Saved as a task")
		run = e.say(b.ID, "run")
	}
	if got := e.found("ask"); !slices.Equal(got, []string{ask.ID}) {
		t.Errorf("ask found %v", got)
	}
	if got := e.found("running"); len(got) != 20 || got[0] != running.ID || got[1] != run.ID {
		t.Errorf("running found %v", got)
	}
}

func TestSearchTreatsOperatorsAsText(t *testing.T) {
	e := newEnv(t, nil)
	b := e.bot("Ada")
	ab := e.say(b.ID, "either a OR b")
	e.say(b.ID, "only a")
	foo := e.say(b.ID, "foo bar")
	e.say(b.ID, "foobar bar")
	near := e.say(b.ID, "NEAR( the station")
	x := e.say(b.ID, "solve for x")

	for query, want := range map[string][]string{
		`a OR b`:           {ab.ID},
		`foo* bar`:         {foo.ID},
		`NEAR(`:            {near.ID},
		`NEAR(the station`: {near.ID},
		`-x`:               {x.ID},
		`x" OR "foo`:       {},
		`text:x`:           {},
		`foo AND bar`:      {},
		`NOT x`:            {},
	} {
		if got := e.found(query); !slices.Equal(got, want) {
			t.Errorf("%q found %v, want %v", query, got, want)
		}
	}
	if got := e.found("foo*"); len(got) != 2 {
		t.Errorf("foo* found %v", got)
	}
	for _, query := range []string{`"`, ``, `  `, `*`, `()`, `^`, `- -`, "\x00", "\xff", "\u0301", "👋", `'; DROP TABLE messages; --`} {
		if got := e.found(query); len(got) != 0 {
			t.Errorf("%q found %v", query, got)
		}
	}
	for _, query := range []string{strings.Repeat("word ", 5000), strings.Repeat("z", 64), strings.Repeat("z", 100_000), strings.Repeat(`"(`, 5000) + "z"} {
		if got := e.found(query); len(got) != 0 {
			t.Errorf("a query of %d bytes found %v", len(query), got)
		}
	}
}

func TestSearchShowsNewestFirstAmongEqualsAndLimits(t *testing.T) {
	e := newEnv(t, nil)
	ada, grace := e.bot("Ada"), e.bot("Grace")
	var want []string
	for i := range 60 {
		bot := ada
		if i%3 == 0 {
			bot = grace
		}
		want = append(want, e.say(bot.ID, "lunch tomorrow").ID)
	}
	slices.Reverse(want)
	for limit, n := range map[int]int{0: 20, -1: 20, 5: 5, 50: 50, 1000: 50} {
		var got []string
		for _, h := range e.search(MessageSearchRequest{Query: "lunch", Limit: limit}) {
			got = append(got, h.MessageID)
		}
		if !slices.Equal(got, want[:n]) {
			t.Errorf("limit %d: got %d hits, want the newest %d in order", limit, len(got), n)
		}
	}
	best := e.say(ada.ID, "lunch lunch lunch")
	e.say(ada.ID, "lunch, and then a very long list of other things that have nothing to do with it at all")
	if got := e.found("lunch"); got[0] != best.ID {
		t.Error("a better match must come before a newer one")
	}
}

func TestSearchLeavesOutWhatTheChatDoesNotShow(t *testing.T) {
	e := newEnv(t, nil)
	ada, old := e.bot("Ada"), e.bot("Old")
	seen := e.say(ada.ID, "a secret plan")
	e.say(ada.ID, "a secret kickoff", func(m *Message) { m.Parts[0].Hidden = true })
	mixed := e.say(ada.ID, "shown", func(m *Message) {
		m.Parts = append(m.Parts, MsgPart{Type: PartText, Text: "secret and hidden", Hidden: true}, MsgPart{Type: PartReasoning, Text: "secret thought"})
	})
	e.say(ada.ID, "a secret call", func(m *Message) { m.CallID = "call-1" })
	archived := e.say(old.ID, "a secret of an archived bot")
	if err := e.m.ArchiveBot(context.Background(), old.ID); err != nil {
		t.Fatal(err)
	}

	if got := e.found("secret"); !slices.Equal(got, []string{seen.ID}) {
		t.Fatalf("found %v, want only %s", got, seen.ID)
	}
	if got := e.found("shown"); !slices.Equal(got, []string{mixed.ID}) {
		t.Fatalf("found %v, want %s", got, mixed.ID)
	}
	if hits := e.search(MessageSearchRequest{Query: "secret", BotID: old.ID}); len(hits) != 0 {
		t.Fatalf("an archived bot was searched: %+v", hits)
	}
	if _, err := e.m.RestoreBot(context.Background(), old.ID); err != nil {
		t.Fatal(err)
	}
	if got := e.found("secret"); len(got) != 2 || !slices.Contains(got, archived.ID) {
		t.Fatalf("a restored bot must be found again: %v", got)
	}
}

func TestMessagesAroundPutsTheMessageInTheMiddle(t *testing.T) {
	e := newEnv(t, nil)
	ctx := context.Background()
	b, other := e.bot("Ada"), e.bot("Grace")
	var ids []string
	for i := range 300 {
		ids = append(ids, e.say(b.ID, fmt.Sprintf("message %d", i)).ID)
		e.say(b.ID, "spoken", func(m *Message) { m.CallID = "call-1" })
		e.say(other.ID, "elsewhere")
	}
	for _, c := range []struct {
		at, limit, from, to int // ids[from:to] is the page
	}{
		{at: 150, limit: 5, from: 148, to: 153},
		{at: 150, limit: 4, from: 148, to: 152},
		{at: 150, limit: 1, from: 150, to: 151},
		{at: 150, limit: 0, from: 125, to: 175},
		{at: 150, limit: 1000, from: 50, to: 250},
		{at: 0, limit: 5, from: 0, to: 3},
		{at: 2, limit: 5, from: 0, to: 5},
		{at: 299, limit: 5, from: 297, to: 300},
		{at: 297, limit: 5, from: 295, to: 300},
		{at: 299, limit: 1, from: 299, to: 300},
	} {
		w, err := e.m.MessagesAround(ctx, MessagesAroundRequest{BotID: b.ID, MessageID: ids[c.at], Limit: c.limit})
		if err != nil {
			t.Fatal(err)
		}
		var got []string
		for _, m := range w.Messages {
			got = append(got, m.ID)
		}
		if !slices.Equal(got, ids[c.from:c.to]) || w.HasMore != (c.from > 0) || w.HasNewer != (c.to < len(ids)) {
			t.Errorf("around %d, limit %d: %d messages, hasMore %v, hasNewer %v; want %d to %d", c.at, c.limit, len(got), w.HasMore, w.HasNewer, c.from, c.to)
		}
	}
}

func TestMessagesAroundRefusesWhatTheChatDoesNotShow(t *testing.T) {
	e := newEnv(t, nil)
	ctx := context.Background()
	ada, grace := e.bot("Ada"), e.bot("Grace")
	m := e.say(ada.ID, "hello")
	spoken := e.say(ada.ID, "spoken", func(m *Message) { m.CallID = "call-1" })
	for name, req := range map[string]MessagesAroundRequest{
		"unknown message":          {BotID: ada.ID, MessageID: "nope"},
		"message of another bot":   {BotID: grace.ID, MessageID: m.ID},
		"message of a phone call":  {BotID: ada.ID, MessageID: spoken.ID},
		"unknown bot":              {BotID: "nope", MessageID: m.ID},
		"message without its bot":  {MessageID: m.ID},
		"bot without its messages": {BotID: ada.ID},
	} {
		if _, err := e.m.MessagesAround(ctx, req); !errors.Is(err, ErrNotFound) {
			t.Errorf("%s: %v", name, err)
		}
	}
	if err := e.m.ArchiveBot(ctx, ada.ID); err != nil {
		t.Fatal(err)
	}
	if _, err := e.m.MessagesAround(ctx, MessagesAroundRequest{BotID: ada.ID, MessageID: m.ID}); !errors.Is(err, ErrNotFound) {
		t.Errorf("archived bot: %v", err)
	}
}
