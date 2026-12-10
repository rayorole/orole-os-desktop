//! Home without an AI account: the choice of one.

use companion_protocol::llm::CliStatus;
use gpui_kit::{
    ClickEvent, Context, Div, FontWeight, ParentElement, SharedString, Styled, div, prelude::FluentBuilder,
    px,
};

use super::{Home, problem_note};
use crate::ui::{Button, Mark, State, theme};

impl Home {
    pub(super) fn sign_in_card(&self, accounts: &[CliStatus], cx: &Context<Self>) -> Div {
        let theme = theme(cx);
        let title = div()
            .text_size(px(17.))
            .line_height(px(25.))
            .font_weight(FontWeight::MEDIUM)
            .child("Sign in to start");
        let about = div().text_color(theme.muted).child("Use the AI plan you already have.");
        let card = div()
            .px(px(20.))
            .pt(px(16.))
            .pb(px(8.))
            .rounded(theme.radius_box)
            .border_1()
            .border_color(theme.glass_line)
            .bg(theme.glass)
            .child(title)
            .child(about)
            .child(div().mt(px(10.)).children(accounts.iter().map(|account| self.account(account, cx))));
        let problem = self.problem.clone().map(|problem| problem_note(problem, cx));
        div().relative().child(self.framed(card, None, cx)).children(problem)
    }

    fn account(&self, account: &CliStatus, cx: &Context<Self>) -> Div {
        let theme = theme(cx);
        let here = self.signing_in.as_ref().is_some_and(|(id, _)| *id == account.id);
        let quiet = |text: &'static str| div().text_size(px(13.)).text_color(theme.muted).child(text);
        let line = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(46.))
            .border_t_1()
            .border_color(theme.border)
            .child(div().flex_1().child(account.name.clone()));
        if here {
            let text = if account.installed {
                "Go on in your browser"
            } else {
                "Downloading, then your browser opens"
            };
            let cancel = Button::quiet("cancel-sign-in", "Cancel")
                .spoken(format!("Cancel signing in to {}", account.name))
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    // It lies where "Sign in" was, so the second half of a double click ends here.
                    if event.click_count() < 2 {
                        this.signing_in = None;
                        cx.notify();
                    }
                }));
            return line.child(Mark::new("signing-in", State::Running)).child(quiet(text)).child(cancel);
        }
        if !account.installed && !account.installable {
            return line.child(quiet("Not available on this PC"));
        }
        let name = if account.installed { "Sign in" } else { "Download and sign in" };
        let chosen = account.clone();
        let id: SharedString = format!("sign-in-{}", account.id).into();
        line.child(
            Button::plain(id, name)
                .spoken(format!("{name} to {}", account.name))
                .when(self.signing_in.is_some(), |button| button.hint("Finish the other one first."))
                .disabled(self.signing_in.is_some())
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    // Cancel lies here too, so this can be the second half of a double click on it.
                    if event.click_count() < 2 {
                        this.sign_in(&chosen, cx);
                    }
                })),
        )
    }

    fn sign_in(&mut self, account: &CliStatus, cx: &mut Context<Self>) {
        if self.signing_in.is_some() {
            return;
        }
        self.problem = None;
        let done = self.app.update(cx, |app, cx| app.sign_in(account, cx));
        let wait = cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.signing_in = None;
                if this.signed_out {
                    this.problem = done.err().map(Into::into);
                }
                cx.notify();
            });
        });
        self.signing_in = Some((account.id.clone(), wait));
        cx.notify();
    }
}
