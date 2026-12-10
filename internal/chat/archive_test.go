package chat

import (
	"context"
	"errors"
	"fmt"
	"reflect"
	"testing"
	"time"
)

func TestArchivedBotsAreListedNewestArchivedFirst(t *testing.T) {
	e := newEnv(t, nil)
	ctx := context.Background()
	if list, err := e.m.ArchivedBots(ctx); err != nil || list == nil || len(list) != 0 {
		t.Fatalf("without archived bots: %v %v", list, err)
	}
	a, b, c := e.bot("A"), e.bot("B"), e.bot("C")
	e.say(b.ID, "last words")
	for _, id := range []string{b.ID, c.ID, a.ID} {
		if err := e.m.ArchiveBot(ctx, id); err != nil {
			t.Fatal(err)
		}
		e.advance(time.Minute)
	}
	active := e.bot("Active")

	list, err := e.m.ArchivedBots(ctx)
	if err != nil || len(list) != 3 || list[0].ID != a.ID || list[1].ID != c.ID || list[2].ID != b.ID {
		t.Fatalf("archived: %+v %v", list, err)
	}
	if list[2].LastMessage == nil || list[2].LastMessage.Text != "last words" || list[2].Instructions != "Be B." {
		t.Fatalf("an archived bot is listed whole: %+v", list[2])
	}
	if bots, err := e.m.Bots(ctx); err != nil || len(bots) != 1 || bots[0].ID != active.ID {
		t.Fatalf("active: %+v %v", bots, err)
	}
}

func TestRestoreBringsAnArchivedBotBack(t *testing.T) {
	e := newEnv(t, nil)
	ctx := context.Background()
	b := e.bot("Ada", func(in *BotInput) {
		in.Config.ToolAccess, in.Config.Skills = ToolAccessRead, []string{"weekly-report"}
		in.Config.Memory = []ScopeAccess{{Scope: ScopeUser, Read: true}}
	})
	if err := e.m.PinBot(ctx, b.ID, true); err != nil {
		t.Fatal(err)
	}
	e.say(b.ID, "before")
	before, err := e.m.Bot(ctx, b.ID)
	if err != nil {
		t.Fatal(err)
	}
	if err := e.m.ArchiveBot(ctx, b.ID); err != nil {
		t.Fatal(err)
	}
	e.advance(time.Hour)

	got, err := e.m.RestoreBot(ctx, b.ID)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(got, before) {
		t.Fatalf("restored %+v, was %+v", got, before)
	}
	events := e.rec.all()
	if last := events[len(events)-1]; last.event != "chat.bot" || last.payload != (BotChange{ID: b.ID, Action: "restored"}) {
		t.Fatalf("last event: %+v", last)
	}
	if list, _ := e.m.ArchivedBots(ctx); len(list) != 0 {
		t.Fatalf("still archived: %+v", list)
	}
	e.send(b.ID, "after")
	e.idle(b.ID)
	if h := e.history(b.ID); len(h) != 3 || h[0].Seq != 1 || replyText(h[0]) != "before" || replyText(h[1]) != "after" {
		t.Fatalf("the conversation must go on where it was: %+v", h)
	}
}

func TestRestoreDropsMemoryThatWasDeletedMeanwhile(t *testing.T) {
	e := newEnv(t, nil)
	ctx := context.Background()
	for _, id := range []string{"shared:work", "shared:home"} {
		if _, err := e.db.Exec(`INSERT INTO memory_scopes(id, name, created_at) VALUES (?, ?, 0)`, id, id); err != nil {
			t.Fatal(err)
		}
	}
	user, home := ScopeAccess{Scope: ScopeUser, Read: true}, ScopeAccess{Scope: "shared:home", Read: true, Write: true}
	b := e.bot("Ada", func(in *BotInput) {
		in.Config.Memory = []ScopeAccess{user, {Scope: "shared:work", Read: true}, home}
	})
	if err := e.m.ArchiveBot(ctx, b.ID); err != nil {
		t.Fatal(err)
	}
	for _, q := range []string{`DELETE FROM bot_memory_access WHERE scope='shared:work'`, `DELETE FROM memory_scopes WHERE id='shared:work'`} {
		if _, err := e.db.Exec(q); err != nil {
			t.Fatal(err)
		}
	}

	got, err := e.m.RestoreBot(ctx, b.ID)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(got.Config.Memory, []ScopeAccess{user, home}) {
		t.Fatalf("memory: %+v", got.Config.Memory)
	}
	if _, err := e.m.SaveBot(ctx, BotInput{ID: got.ID, Name: "Grace", Config: got.Config}); err != nil {
		t.Fatalf("a restored bot must save with its own settings: %v", err)
	}
}

func TestRestoreRefusesABotThatIsNotArchived(t *testing.T) {
	e := newEnv(t, nil)
	b := e.bot("Ada")
	n := len(e.rec.all())
	for _, id := range []string{b.ID, "nope", ""} {
		if _, err := e.m.RestoreBot(context.Background(), id); !errors.Is(err, ErrNotFound) {
			t.Errorf("restore %q: %v", id, err)
		}
	}
	if len(e.rec.all()) != n {
		t.Error("a refused restore must not be announced")
	}
}

func TestRestoreKeepsTheBotLimit(t *testing.T) {
	e := newEnv(t, nil)
	ctx := context.Background()
	first := e.bot("First")
	if err := e.m.ArchiveBot(ctx, first.ID); err != nil {
		t.Fatal(err)
	}
	var last Bot
	for i := range MaxBots {
		last = e.bot(fmt.Sprintf("Bot %d", i))
	}
	if _, err := e.m.RestoreBot(ctx, first.ID); !errors.Is(err, ErrInvalid) {
		t.Fatalf("restore at the limit: %v", err)
	}
	if _, err := e.m.RestoreBot(ctx, last.ID); !errors.Is(err, ErrNotFound) {
		t.Fatalf("restore of an active bot at the limit: %v", err)
	}
	if list, _ := e.m.ArchivedBots(ctx); len(list) != 1 {
		t.Fatalf("a refused bot must stay archived: %+v", list)
	}
	if err := e.m.ArchiveBot(ctx, last.ID); err != nil {
		t.Fatal(err)
	}
	if _, err := e.m.RestoreBot(ctx, first.ID); err != nil {
		t.Fatalf("restore below the limit: %v", err)
	}
}
