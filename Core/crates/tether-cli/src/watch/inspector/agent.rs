//! The Agent tab, with the Mac's sections and labels: the MCP server, a way to connect an agent,
//! and the activity list.
//!
//! It makes no tool calls. The view reaches Tether over the MCP server, so that server is on while
//! there is anything to show. No tool tells a caller which agents are connected or what they did,
//! so Activity says where to see them. Set Up… hands the command that connects an agent to the
//! terminal's clipboard (OSC 52) and shows it, to be run in a shell.

use super::super::input::Key;
use super::controls::{Act, Control, Form, Item};
use super::{Answer, Context, Effects, Tab, Ui};

/// The clients Set Up… offers: the menu's key, the name, and the command that connects it.
const CLIENTS: [(char, &str, &str); 3] = [
    ('c', "Claude Code", "tether mcp setup claude"),
    ('x', "Codex", "tether mcp setup codex"),
    ('o', "Another Client (JSON)", "tether mcp config"),
];

/// The one row that does something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SetUp;

#[derive(Default)]
pub struct Agent {
    form: Form<SetUp>,
    /// The command last asked for, shown under Set Up….
    command: Option<&'static str>,
}

impl Agent {
    fn items(&self, context: &Context) -> Vec<Item<SetUp>> {
        let mut items = vec![
            Item::Heading("MCP Server".into()),
            Item::Note(format!(
                "● On. This view is connected to it, and it offers {} tools.",
                context.tools.len()
            )),
            Item::Heading("Connect an Agent".into()),
            Item::Note("Claude Code, Codex, Cursor, VS Code and more".into()),
            Item::row(SetUp, "Set Up…", Control::Button),
        ];
        if let Some(command) = self.command {
            items.push(Item::Note("Run this in a shell:".into()));
            items.push(Item::Note(command.into()));
        }
        items.push(Item::Heading("Activity".into()));
        items.push(Item::Note(
            "Tether does not tell this command what agents did, or which are connected. The Agent \
             tab of the Tether app, or of a paired browser, lists both."
                .into(),
        ));
        items
    }

    fn set_up(effects: &mut Effects) {
        effects.ui = Some(Ui::Menu {
            title: "Connect".into(),
            choices: CLIENTS
                .iter()
                .enumerate()
                .map(|(index, (key, name, _))| (*key, (*name).to_owned(), index as u32))
                .collect(),
        });
    }
}

impl Tab for Agent {
    fn title(&self) -> &'static str {
        "Agent"
    }

    fn short(&self) -> &'static str {
        "Agent"
    }

    fn unavailable(&self, _: &Context) -> Option<String> {
        None
    }

    fn reset(&mut self) {
        *self = Self::default();
    }

    fn due(&mut self, _: &Context, _: &mut Effects) {}

    fn answer(&mut self, _: u32, _: Answer, _: &Context, _: &mut Effects) {}

    fn key(&mut self, key: Key, context: &Context, effects: &mut Effects) -> bool {
        match self.form.key(key, &self.items(context)) {
            Some(Act::Activate(SetUp)) => Self::set_up(effects),
            Some(_) => {}
            None => return false,
        }
        true
    }

    fn click(&mut self, line: usize, _: &Context, effects: &mut Effects) {
        if self.form.click(line).is_some() {
            Self::set_up(effects);
        }
    }

    fn scroll(&mut self, by: isize) {
        self.form.scroll(by);
    }

    fn chosen(&mut self, id: u32, _: Option<String>, _: &Context, effects: &mut Effects) {
        if let Some((_, _, command)) = CLIENTS.get(id as usize) {
            self.command = Some(command);
            effects.copy = Some(((*command).to_owned(), format!("`{command}`")));
        }
    }

    fn draw(&mut self, width: usize, rows: usize, focused: bool, context: &Context) -> Vec<String> {
        let items = self.items(context);
        self.form.draw(&items, None, width, rows, focused)
    }

    fn hint(&self, _: &Context) -> String {
        "Return sets up an agent".into()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::context;
    use super::super::{Mirror, strip};
    use super::*;
    use crate::watch::Meta;

    fn plain(tab: &mut Agent, context: &Context, width: usize) -> Vec<String> {
        tab.draw(width, 30, true, context)
            .iter()
            .map(|line| {
                assert_eq!(strip(line).chars().count(), width, "{:?}", strip(line));
                strip(line).trim_end().to_owned()
            })
            .collect()
    }

    #[test]
    fn it_shows_the_server_setup_and_what_cannot_be_read() {
        let (meta, mirror) = (Meta::default(), Mirror::default());
        let tools = vec!["tap".to_owned(), "swipe".to_owned()];
        let context = context(None, &meta, &mirror, &tools);
        let mut tab = Agent::default();
        let mut effects = Effects::default();
        tab.due(&context, &mut effects);
        assert!(effects.calls.is_empty());
        assert!(tab.unavailable(&context).is_none());
        let lines = plain(&mut tab, &context, 48);
        let headings: Vec<&str> = lines
            .iter()
            .filter(|line| line.starts_with(' ') && !line.starts_with("  "))
            .map(|line| line.trim())
            .collect();
        assert_eq!(headings, ["MCP Server", "Connect an Agent", "Activity"]);
        let text = lines.join(" ");
        assert!(text.contains("offers 2 tools"), "{text}");
        assert!(text.contains("Set Up…"), "{text}");
        assert!(text.contains("does not tell this command"), "{text}");
        for width in [20, 32] {
            plain(&mut tab, &context, width);
        }
    }

    #[test]
    fn set_up_hands_over_the_command_and_shows_it() {
        let (meta, mirror) = (Meta::default(), Mirror::default());
        let context = context(None, &meta, &mirror, &[]);
        let mut tab = Agent::default();
        for key in [Key::Enter, Key::Char(' ')] {
            let mut effects = Effects::default();
            assert!(tab.key(key, &context, &mut effects));
            let Some(Ui::Menu { choices, .. }) = effects.ui else {
                panic!("a menu");
            };
            assert_eq!(choices.len(), 3);
            assert_eq!(choices[1], ('x', "Codex".to_owned(), 1));
        }
        let mut effects = Effects::default();
        tab.chosen(0, Some(String::new()), &context, &mut effects);
        assert_eq!(
            effects.copy,
            Some((
                "tether mcp setup claude".to_owned(),
                "`tether mcp setup claude`".to_owned()
            ))
        );
        let lines = plain(&mut tab, &context, 48);
        assert!(
            lines
                .iter()
                .any(|line| line.trim() == "tether mcp setup claude"),
            "{lines:#?}"
        );

        // A click on the button does the same; one elsewhere does nothing.
        let line = lines
            .iter()
            .position(|line| line.trim() == "Set Up…")
            .expect("button");
        let mut effects = Effects::default();
        tab.click(line, &context, &mut effects);
        assert!(effects.ui.is_some());
        let mut effects = Effects::default();
        tab.click(0, &context, &mut effects);
        assert!(effects.ui.is_none());
        assert!(!tab.key(Key::Char('z'), &context, &mut Effects::default()));
    }
}
