use std::time::{Duration, Instant};

use companion_theme::{Kind, Parsed, Rgba, Theme, Tokens, contrast, mix, parse, ready, set_token};

fn hex(v: u32) -> Rgba {
    let part = |shift: u32| ((v >> shift) & 255) as f32 / 255.0;
    Rgba { r: part(16), g: part(8), b: part(0), a: 1.0 }
}

#[track_caller]
fn same(a: Rgba, b: Rgba) {
    let near = |x: f32, y: f32| (x - y).abs() <= 0.501 / 255.0;
    assert!(near(a.r, b.r) && near(a.g, b.g) && near(a.b, b.b) && near(a.a, b.a), "{a:?} is not {b:?}");
}

/// The colour that `value` gives as light `--brand`, or nothing when it was refused.
fn color(value: &str) -> Option<Rgba> {
    let parsed = parse(&format!(":root {{\n  --brand: {value};\n}}"));
    if errors(&parsed).is_empty() {
        return Some(parsed.theme.light.brand);
    }
    assert_eq!(parsed.theme, Theme::default(), "{value} was refused but changed the theme");
    None
}

fn errors(parsed: &Parsed) -> Vec<(usize, &str)> {
    parsed.problems.iter().filter(|p| p.kind == Kind::Error).map(|p| (p.line, p.text.as_str())).collect()
}

fn lines(parsed: &Parsed, kind: Kind) -> Vec<usize> {
    parsed.problems.iter().filter(|p| p.kind == kind).map(|p| p.line).collect()
}

/// Line, text and surface of every warning about contrast.
fn hard_to_read(parsed: &Parsed) -> Vec<(usize, &str, &str)> {
    let warnings = parsed.problems.iter().filter(|p| p.kind == Kind::Warning);
    warnings
        .filter_map(|p| {
            let (_, names) = p.text.split_once("is hard to read. Make --")?;
            let (text, surface) = names.strip_suffix(" differ more.")?.split_once(" and --")?;
            Some((p.line, text, surface))
        })
        .collect()
}

#[test]
fn companion_theme_has_the_values_of_the_design() {
    let light = Tokens {
        background: hex(0xffffff),
        foreground: hex(0x171717),
        sidebar: hex(0xf8f8f7),
        card: hex(0xffffff),
        popover: hex(0xffffff),
        accent: hex(0xf0f0ef),
        muted_foreground: hex(0x62625f),
        border: hex(0xe7e7e5),
        input: hex(0xd2d2cf),
        primary: hex(0x171717),
        primary_foreground: hex(0xffffff),
        brand: hex(0x1f3fe0),
        attention: hex(0xd98a0b),
        success: hex(0x17774f),
        destructive: hex(0xb3261e),
    };
    let dark = Tokens {
        background: hex(0x131313),
        foreground: hex(0xededeb),
        sidebar: hex(0x181818),
        card: hex(0x1b1b1b),
        popover: hex(0x202020),
        accent: hex(0x262626),
        muted_foreground: hex(0xa0a09d),
        border: hex(0x292929),
        input: hex(0x3a3a39),
        primary: hex(0xf1f1ef),
        primary_foreground: hex(0x131313),
        brand: hex(0x5873ff),
        attention: hex(0xeaa93a),
        success: hex(0x5cc796),
        destructive: hex(0xff8a80),
    };
    let want = Theme {
        light,
        dark,
        radius: 10.0,
        font_sans: "Host Grotesk".into(),
        font_mono: "IBM Plex Mono".into(),
    };

    let (name, css) = ready()[0];
    assert_eq!(name, "Companion");
    assert_eq!(parse(css).theme, want);
    assert_eq!(Theme::default(), want);
    assert_eq!(parse("").theme, want, "nothing written is the default theme");
}

#[test]
fn ready_themes_have_no_problems_and_differ() {
    let themes = ready();
    assert_eq!(themes.map(|t| t.0), ["Companion", "Cobalt", "Moss", "Plum"]);
    for (i, (name, css)) in themes.iter().enumerate() {
        let parsed = parse(css);
        assert!(parsed.problems.is_empty(), "{name}: {:?}", parsed.problems);
        assert!(themes[..i].iter().all(|other| parse(other.1).theme != parsed.theme), "{name} is a copy");
    }
}

#[test]
fn ready_themes_are_readable() {
    for (name, css) in ready() {
        let theme = parse(css).theme;
        for (mode, t) in [("light", theme.light), ("dark", theme.dark)] {
            let surfaces = [
                ("background", t.background),
                ("sidebar", t.sidebar),
                ("card", t.card),
                ("popover", t.popover),
                ("accent", t.accent),
            ];
            let texts = [
                ("foreground", t.foreground),
                ("muted-foreground", t.muted_foreground),
                ("success", t.success),
                ("destructive", t.destructive),
            ];
            let mut pairs = vec![("primary-foreground", t.primary_foreground, "primary", t.primary)];
            for (text, a) in texts {
                pairs.extend(surfaces.map(|(surface, b)| (text, a, surface, b)));
            }
            for (text, a, surface, b) in pairs {
                let ratio = contrast(a, b);
                assert!(ratio >= 4.5, "{name} {mode}: {text} on {surface} is {ratio:.2}");
            }
        }
    }
}

#[test]
fn reads_every_way_to_write_a_colour() {
    let cases = [
        ("#1af", 0x11aaff, 1.0),
        ("#1AF8", 0x11aaff, 136.0 / 255.0),
        ("#1f3fe0", 0x1f3fe0, 1.0),
        ("#1f3fe080", 0x1f3fe0, 128.0 / 255.0),
        ("rgb(31, 63, 224)", 0x1f3fe0, 1.0),
        ("rgba(31,63,224,.5)", 0x1f3fe0, 0.5),
        ("RGB(31 63 224 / 50%)", 0x1f3fe0, 0.5),
        ("rgb(100% 0% 20%)", 0xff0033, 1.0),
        ("rgb(300 -20 0)", 0xff0000, 1.0),
        ("hsl(120, 100%, 25%)", 0x008000, 1.0),
        ("hsla(240, 100%, 50%, 0.25)", 0x0000ff, 0.25),
        ("hsl(0.5turn 100% 50%)", 0x00ffff, 1.0),
        ("hsl(-120deg 100% 50%)", 0x0000ff, 1.0),
        ("222.2 84% 4.9%", 0x020817, 1.0),
        ("0 0% 100% / 0.1", 0xffffff, 0.1),
        ("oklch(0.145 0 0)", 0x0a0a0a, 1.0),
        ("oklch(0.556 0 0)", 0x737373, 1.0),
        ("oklch(0.577 0.245 27.325)", 0xe7000b, 1.0),
        ("oklch(62.3% 0.214 259.815)", 0x2b7fff, 1.0),
        ("oklch(1 0 none / 10%)", 0xffffff, 0.1),
        ("rebeccapurple", 0x663399, 1.0),
        ("White", 0xffffff, 1.0),
        ("yellowgreen", 0x9acd32, 1.0),
        ("aliceblue", 0xf0f8ff, 1.0),
    ];
    for (value, rgb, a) in cases {
        let got = color(value).unwrap_or_else(|| panic!("{value} was refused"));
        println!("{value}");
        same(got, Rgba { a, ..hex(rgb) });
    }
    assert_eq!(color("transparent").unwrap().a, 0.0);
}

#[test]
fn refuses_what_is_not_a_colour() {
    let values = [
        "#12",
        "#12345",
        "#ggg",
        "#1f3fe0 #fff",
        "#é1",
        "blurple",
        "rgb(1 2)",
        "rgb(1 2 3 4)",
        "rgb(1,2,3,4,5)",
        "rgb(1 2 3 / 1 / 1)",
        "rgb(nan inf 0)",
        "rgb(1e99 0 0)",
        "rgb(1 2 3",
        "hsl(a b c)",
        "255 255 255",
        "oklch(1, 0, 0)",
        "calc(1px)",
        "var(--primary)",
        "url(https://example.com/a.png)",
        "url(data:image/png;base64,AAAA)",
        "url(\"data:image/svg+xml;utf8,<svg/>\")",
        "image-set(\"a.png\" 1x)",
        "",
    ];
    for value in values {
        assert_eq!(color(value), None, "{value}");
    }
}

#[test]
fn extreme_numbers_stay_colours() {
    for value in
        ["oklch(1e30 1e30 1e30)", "oklch(-1 -1 -1)", "hsl(1e38 1e38% 1e38%)", "rgb(1e38 -1e38 0 / 1e38)"]
    {
        let c = color(value).unwrap();
        for part in [c.r, c.g, c.b, c.a] {
            assert!((0.0..=1.0).contains(&part), "{value}: {c:?}");
        }
    }
}

const SHADCN_HSL: &str = r#"@tailwind base;
@tailwind components;
@tailwind utilities;

@layer base {
  :root {
    --background: 0 0% 100%;
    --foreground: 240 10% 3.9%;
    --card: 0 0% 100%;
    --card-foreground: 240 10% 3.9%;
    --popover: 0 0% 100%;
    --popover-foreground: 240 10% 3.9%;
    --primary: 240 5.9% 10%;
    --primary-foreground: 0 0% 98%;
    --secondary: 240 4.8% 95.9%;
    --secondary-foreground: 240 5.9% 10%;
    --muted: 240 4.8% 95.9%;
    --muted-foreground: 240 3.8% 46.1%;
    --accent: 240 4.8% 95.9%;
    --accent-foreground: 240 5.9% 10%;
    --destructive: 0 84.2% 60.2%;
    --destructive-foreground: 0 0% 98%;
    --border: 240 5.9% 90%;
    --input: 240 5.9% 90%;
    --ring: 240 10% 3.9%;
    --chart-1: 12 76% 61%;
    --chart-2: 173 58% 39%;
    --radius: 0.5rem;
    --sidebar-background: 0 0% 98%;
    --sidebar-foreground: 240 5.3% 26.1%;
    --sidebar-primary: 240 5.9% 10%;
    --sidebar-primary-foreground: 0 0% 98%;
    --sidebar-accent: 240 4.8% 95.9%;
    --sidebar-border: 220 13% 91%;
    --sidebar-ring: 217.2 91.2% 59.8%;
  }
  .dark {
    --background: 240 10% 3.9%;
    --foreground: 0 0% 98%;
    --card: 240 10% 3.9%;
    --popover: 240 10% 3.9%;
    --primary: 0 0% 98%;
    --primary-foreground: 240 5.9% 10%;
    --muted-foreground: 240 5% 64.9%;
    --accent: 240 3.7% 15.9%;
    --destructive: 0 62.8% 30.6%;
    --border: 240 3.7% 15.9%;
    --input: 240 3.7% 15.9%;
    --chart-1: 220 70% 50%;
    --sidebar-background: 240 5.9% 10%;
    --sidebar-primary: 224.3 76.3% 48%;
  }
}

@layer base {
  * {
    @apply border-border;
  }
  body {
    @apply bg-background text-foreground;
    font-feature-settings: "rlig" 1, "calt" 1;
  }
}
"#;

const SHADCN_OKLCH: &str = r#"@import "tailwindcss";
@import "tw-animate-css";

@custom-variant dark (&:is(.dark *));

:root {
  --radius: 0.625rem;
  --background: oklch(1 0 0);
  --foreground: oklch(0.145 0 0);
  --card: oklch(1 0 0);
  --card-foreground: oklch(0.145 0 0);
  --popover: oklch(1 0 0);
  --primary: oklch(0.205 0 0);
  --primary-foreground: oklch(0.985 0 0);
  --secondary: oklch(0.97 0 0);
  --muted: oklch(0.97 0 0);
  --muted-foreground: oklch(0.556 0 0);
  --accent: oklch(0.97 0 0);
  --accent-foreground: oklch(0.205 0 0);
  --destructive: oklch(0.577 0.245 27.325);
  --border: oklch(0.922 0 0);
  --input: oklch(0.922 0 0);
  --ring: oklch(0.708 0 0);
  --chart-1: oklch(0.646 0.222 41.116);
  --sidebar: oklch(0.985 0 0);
  --sidebar-primary: oklch(0.205 0 0);
  --font-sans: ui-sans-serif, system-ui, 'Segoe UI', sans-serif;
  --font-serif: Georgia, serif;
  --font-mono: "JetBrains Mono", monospace;
  --shadow-sm: 0 1px 3px 0px hsl(0 0% 0% / 0.10), 0 1px 2px -1px hsl(0 0% 0% / 0.10);
  --tracking-normal: 0em;
  --spacing: 0.25rem;
}

.dark {
  --radius: 0.625rem;
  --background: oklch(0.145 0 0);
  --foreground: oklch(0.985 0 0);
  --card: oklch(0.205 0 0);
  --popover: oklch(0.205 0 0);
  --primary: oklch(0.922 0 0);
  --primary-foreground: oklch(0.205 0 0);
  --muted-foreground: oklch(0.708 0 0);
  --accent: oklch(0.269 0 0);
  --destructive: oklch(0.704 0.191 22.216);
  --border: oklch(1 0 0 / 10%);
  --input: oklch(1 0 0 / 15%);
  --sidebar: oklch(0.205 0 0);
  --sidebar-primary: oklch(0.488 0.243 264.376);
}

@theme inline {
  --color-background: var(--background);
  --radius-sm: calc(var(--radius) - 4px);
  --font-sans: var(--font-sans);
}
"#;

#[test]
fn shadcn_theme_with_layers_can_be_pasted() {
    let parsed = parse(SHADCN_HSL);
    // Its red is at most 3.76:1 in light and 1.99:1 in dark.
    assert_eq!(hard_to_read(&parsed), [(21, "destructive", "sidebar"), (46, "destructive", "sidebar")]);
    assert_eq!(parsed.problems.len(), 2, "{:?}", parsed.problems);
    let theme = parsed.theme;
    same(theme.light.foreground, hex(0x09090b));
    same(theme.light.muted_foreground, hex(0x71717a));
    same(theme.light.sidebar, hex(0xfafafa));
    same(theme.dark.background, hex(0x09090b));
    same(theme.dark.sidebar, hex(0x18181b));
    assert_eq!(theme.radius, 8.0);
    assert_eq!(theme.light.brand, theme.light.primary);
    assert_eq!(theme.light.success, Theme::default().light.success);
}

#[test]
fn shadcn_theme_with_oklch_can_be_pasted() {
    let Parsed { theme, problems } = parse(SHADCN_OKLCH);
    assert!(problems.is_empty(), "{problems:?}");
    same(theme.light.muted_foreground, hex(0x737373));
    same(theme.dark.card, hex(0x171717));
    same(theme.dark.border, Rgba { a: 0.1, ..hex(0xffffff) });
    assert_eq!(theme.radius, 10.0);
    assert_eq!(theme.font_sans, "Segoe UI", "families Windows does not know are passed over");
    assert_eq!(theme.font_mono, "JetBrains Mono");
}

#[test]
fn without_brand_the_primary_colour_is_used() {
    let theme = parse(":root { --primary: #2c4a1e; } .dark { --radius: 4px; }").theme;
    assert_eq!(theme.light.brand, hex(0x2c4a1e));
    assert_eq!(theme.dark.brand, Theme::default().dark.brand, "dark has no own primary");

    let theme = parse(":root { --brand: #ff0000; --primary: #2c4a1e; }").theme;
    assert_eq!(theme.light.brand, hex(0xff0000));

    let theme = parse(":root { --primary: #2c4a1e; --brand: nope; }").theme;
    assert_eq!(theme.light.brand, Theme::default().light.brand, "a wrong value falls back to the default");
}

#[test]
fn nothing_outside_the_two_blocks_counts() {
    let sources = [
        "@import url(https://example.com/a.css;b);\n@import \"x.css\";",
        "@font-face { font-family: x; src: url(https://example.com/x.woff); --brand: #f00; }",
        "@media (prefers-color-scheme: dark) { :root { --brand: #f00; } .dark { --brand: #f00; } }",
        "body { --brand: #f00; background: url(x.png) }",
        ".dark .card { --brand: #f00; } html:root { --brand: #f00; } .darker { --brand: #f00 }",
        ":root { .inner { --brand: #f00; } }",
        "@layer a { body { :root { --brand: #f00; } } }",
        "/* :root { --brand: #f00; } */",
        "body::after { content: \"} :root { --brand: #f00; }\"; }",
        r#"body::after{content:"\"} :root{--brand:#f00}";}"#,
        r"body::after{content:'\'} :root{--brand:#f00}';}",
        "@theme inline { --brand: #f00; }",
    ];
    for css in sources {
        let parsed = parse(css);
        assert_eq!(parsed.theme, Theme::default(), "{css}");
        assert!(parsed.problems.is_empty(), "{css}: {:?}", parsed.problems);
    }
}

#[test]
fn an_escaped_quote_does_not_swallow_the_next_block() {
    for before in [r#"a{content:"\""}"#, r"a{content:'\''}", r#"a{content:"\\"}"#, r#".a\"b{}"#] {
        let parsed = parse(&format!(r#"{before}:root{{--font-sans:"Aptos";--brand:#f00}}"#));
        assert!(parsed.problems.is_empty(), "{before}: {:?}", parsed.problems);
        assert_eq!(parsed.theme.light.brand, hex(0xff0000), "{before}");
        assert_eq!(parsed.theme.font_sans, "Aptos", "{before}");
    }
}

#[test]
fn every_kind_of_space_is_a_space() {
    for space in ['\u{a0}', '\u{b}', '\u{85}', '\u{2003}', '\u{2028}', '\u{3000}'] {
        let css =
            "_:root_{\n__--brand_:_#f00_;_\n_--font-sans:_Segoe_UI;\n__--accent:_rgb(240_241_242)_\n_}_\n_"
                .replace('_', &space.to_string());
        let parsed = parse(&css);
        assert!(parsed.problems.is_empty(), "{space:?}: {:?}", parsed.problems);
        assert_eq!(parsed.theme.light.brand, hex(0xff0000), "{space:?}");
        assert_eq!(parsed.theme.light.accent, hex(0xf0f1f2), "{space:?}");
        assert_eq!(parsed.theme.font_sans, "Segoe UI", "{space:?}");
    }
}

#[test]
fn a_wrong_value_names_its_line_and_the_rest_applies() {
    let css = ":root {\n  /* two\n     lines */\n  --brand: blurple;\n  --accent: #abcdef;\n  --radius: big;\r\n  \
               --font-sans: url(x);\n  --input: #123456\n}\n.dark { --border: #11; --brand: #abcdef }";
    let parsed = parse(css);
    assert_eq!(lines(&parsed, Kind::Error), [4, 6, 7, 10]);
    assert_eq!(parsed.problems[0].text, "“blurple” isn’t a colour.");
    assert_eq!(parsed.problems[1].text, "--radius needs a size, like 10px.");

    let mut want = Theme::default();
    want.light.accent = hex(0xabcdef);
    want.light.input = hex(0x123456);
    want.dark.brand = hex(0xabcdef);
    assert_eq!(parsed.theme, want);
}

#[test]
fn typing_mistakes_only_cost_their_own_line() {
    let blue = |css: &str, line: usize| {
        let parsed = parse(css);
        assert_eq!(errors(&parsed).iter().map(|e| e.0).collect::<Vec<_>>(), [line], "{css}");
        assert_eq!(parsed.theme.light.brand, hex(0x0000ff), "{css}");
    };
    blue(":root {\n  --accent: #eeeeee\n  --brand: #00f;\n}", 2);
    blue(":root {\n  --acc\n  --brand: #00f;\n}", 2);
    blue(":root {\n  accent: #eee;\n  --brand: #00f;\n}", 2);
    blue(":root {\n  --accent:;\n  --brand: #00f;\n}", 2);
    blue(":root {\n  --accent: rgb(1, 2, 3;\n  --brand: #00f;\n}", 2);
    blue(":root {\n  --accent: \"#eee;\n  --brand: #00f;\n}", 2);
    blue(":root {\n  --accent: {};\n  --brand: #00f;\n}", 2);
    blue(":root {\n  --brand: #00f;\n", 1);
    blue(":root {\n  --brand: #00f;\n}\n}", 4);
    blue("--accent: #eee;\n:root {\n  --brand: #00f;\n}", 1);
    blue("/* a /* b */ c */\n:root {\n  --brand: #00f;\n}", 1);
    blue(":root {\n  --brand: #00f;\n}\n/* never closed", 4);

    let parsed = parse(":root {\n  --accent: #eee;\n\n.dark {\n  --brand: #00f;\n}");
    assert_eq!(lines(&parsed, Kind::Error), [1]);
    assert_eq!(parsed.theme.light.accent, hex(0xeeeeee));
    assert_eq!(parsed.theme.dark.brand, hex(0x0000ff));
}

#[test]
fn unknown_names_give_a_warning() {
    let parsed = parse(":root {\n  --brnad: #f00;\n  color-scheme: light;\n}");
    assert_eq!(lines(&parsed, Kind::Warning), [2, 3]);
    assert_eq!(parsed.problems[0].text, "Companion doesn’t use --brnad.");
    assert_eq!(parsed.theme, Theme::default());
}

#[test]
fn corners_stay_between_0_and_20() {
    let cases = [
        ("0", 0.0),
        ("0px", 0.0),
        ("6.5px", 6.5),
        (".5rem", 8.0),
        ("20px", 20.0),
        ("3rem", 20.0),
        ("-4px", 0.0),
        ("12PX", 12.0),
        ("1Rem", 16.0),
    ];
    for (value, want) in cases {
        let parsed = parse(&format!(":root {{ --radius: {value}; }}"));
        assert!(parsed.problems.is_empty(), "{value}: {:?}", parsed.problems);
        assert_eq!(parsed.theme.radius, want, "{value}");
    }
    for value in ["10", "nanpx", "infpx", "1e99px", "10 px", "calc(1px)", "50%"] {
        let parsed = parse(&format!(":root {{ --radius: {value}; }}"));
        assert_eq!(errors(&parsed).len(), 1, "{value}");
        assert_eq!(parsed.theme.radius, 10.0, "{value}");
    }
}

#[test]
fn fonts_are_names_only() {
    let sans = |value: &str| {
        let parsed = parse(&format!(":root {{ --font-sans: {value}; }}"));
        (parsed.theme.font_sans.clone(), errors(&parsed).len())
    };
    assert_eq!(sans("Aptos"), ("Aptos".into(), 0));
    assert_eq!(sans("'Segoe UI Variable', sans-serif"), ("Segoe UI Variable".into(), 0));
    assert_eq!(sans("\"源ノ角ゴシック\", serif"), ("源ノ角ゴシック".into(), 0));
    assert_eq!(sans("system-ui, sans-serif"), ("Host Grotesk".into(), 0));
    assert_eq!(sans("var(--x)"), ("Host Grotesk".into(), 1));
    assert_eq!(sans("a\0b"), ("Host Grotesk".into(), 1));
    assert_eq!(sans(&"x".repeat(1000)), ("Host Grotesk".into(), 1));
}

#[test]
fn surfaces_are_opaque() {
    let theme = parse(".dark { --background: transparent; --card: rgb(255 255 255 / 10%); }").theme;
    assert_eq!(theme.dark.background, hex(0x131313));
    same(theme.dark.card, hex(0x2b2b2b));
}

#[test]
fn unreadable_text_gives_a_warning_and_still_applies() {
    let css = ":root {\n  --background: #fff;\n  --foreground: #eee;\n}\n.dark {\n  --primary: #222;\n}";
    let parsed = parse(css);
    assert_eq!(lines(&parsed, Kind::Error), []);
    assert_eq!(lines(&parsed, Kind::Warning), [3, 6]);
    assert!(parsed.problems[0].text.contains("--foreground"), "{:?}", parsed.problems);
    assert!(parsed.problems[1].text.contains("--primary-foreground"), "{:?}", parsed.problems);
    assert_eq!(parsed.theme.light.foreground, hex(0xeeeeee));

    let faded = parse(":root { --foreground: #17171720; }");
    assert_eq!(lines(&faded, Kind::Warning), [1], "see-through text is judged as it looks");
}

#[test]
fn every_text_colour_is_checked_where_it_is_used() {
    for surface in ["background", "sidebar", "card", "popover"] {
        let parsed = parse(&format!(":root {{\n  --accent: #f0f0ef;\n  --{surface}: #8a8a8a;\n}}"));
        for text in ["muted-foreground", "success", "destructive"] {
            assert!(hard_to_read(&parsed).contains(&(3, text, surface)), "{:?}", parsed.problems);
        }
        assert_eq!(lines(&parsed, Kind::Error), []);
    }

    let white = parse(":root {\n  --success: #fff;\n  --destructive: #fff;\n}");
    assert_eq!(hard_to_read(&white), [(2, "success", "background"), (3, "destructive", "background")]);

    let dark_in_light = parse(":root {\n  --foreground: #f8f8f2;\n  --background: #282a36;\n}");
    for text in ["muted-foreground", "success", "destructive"] {
        assert!(
            hard_to_read(&dark_in_light).contains(&(3, text, "background")),
            "{:?}",
            dark_in_light.problems
        );
    }
}

#[test]
fn contrast_and_mix() {
    assert!((contrast(hex(0x000000), hex(0xffffff)) - 21.0).abs() < 0.01);
    assert!((contrast(hex(0x777777), hex(0xffffff)) - 4.48).abs() < 0.01);
    assert_eq!(contrast(hex(0x1f3fe0), hex(0xffffff)), contrast(hex(0xffffff), hex(0x1f3fe0)));

    same(mix(hex(0xff0000), hex(0x0000ff), 0.0), hex(0xff0000));
    same(mix(hex(0xff0000), hex(0x0000ff), 1.0), hex(0x0000ff));
    same(mix(hex(0xf8f8f7), hex(0x171717), 0.09), hex(0xe4e4e3));
    let clear = Rgba { a: 0.0, ..hex(0x000000) };
    same(mix(hex(0x1f3fe0), clear, 0.4), Rgba { a: 0.6, ..hex(0x1f3fe0) });
    same(mix(clear, clear, 0.5), clear);
}

#[test]
fn set_token_keeps_comments_and_order() {
    let css = "/* mine */\n:root {\n  --brand: #fff; /* old */\n  --accent: #eee;\n}\n\n.dark {\n  --brand: /* a */ #000 /* b */;\n}\n";
    assert_eq!(set_token(css, false, "brand", "#123456"), css.replace("#fff", "#123456"));
    assert_eq!(set_token(css, true, "brand", "#123456"), css.replace("#000", "#123456"));
    assert_eq!(
        set_token(css, false, "input", "#123456"),
        css.replace("#eee;\n", "#eee;\n  --input: #123456;\n"),
    );
    assert_eq!(set_token(css, true, "radius", "4px"), css.replace("#eee;\n", "#eee;\n  --radius: 4px;\n"));
    assert_eq!(set_token("", true, "brand", "#123456"), ".dark {\n  --brand: #123456;\n}\n");
    assert_eq!(set_token(":root {}", false, "brand", "red"), ":root {\n  --brand: red;\n}");
}

#[test]
fn set_token_keeps_windows_line_ends() {
    let set = |css: &str, dark| set_token(css, dark, "brand", "#123456");
    let css = ":root {\r\n  --accent: #eee;\r\n}\r\n";
    assert_eq!(set(css, false), ":root {\r\n  --accent: #eee;\r\n  --brand: #123456;\r\n}\r\n");
    assert_eq!(set(css, true), format!("{css}\r\n.dark {{\r\n  --brand: #123456;\r\n}}\r\n"));
    assert_eq!(set("\r\n:root {}", false), "\r\n:root {\r\n  --brand: #123456;\r\n}");
    assert_eq!(set(":root {\r\n", false), ":root {\r\n\r\n  --brand: #123456;\r\n");
}

const BROKEN: [&str; 38] = [
    "",
    "hello",
    ":root",
    ":root {",
    ":root { --brand",
    ":root { --brand:",
    ":root { --brand: #f00",
    ":root { --brand: #f00 }",
    ":root { --accent: #f00 /* } */ }",
    ":root { --accent: #f00 /* open",
    ":root { --accent: \"open",
    ":root { --accent: url(open",
    ":root { --accent: #f00\n  --brand: #0f0\n  --brand: oops; }",
    ":root { --brand: #f00; --brand: #0f0; } :root { --brand: #00f; }",
    ":root { --accent: #f00;\n.dark { --accent: #0f0; }",
    ".dark { --accent: #f00;\n:root { --accent: #0f0; ",
    "@layer base { :root { --accent: #f00; }",
    "@layer base { .dark { --accent: #f00",
    "@media print { :root { --brand: #f00; ",
    "} } }",
    "/* /* */ */ :root { --accent: #f00; }",
    "/* open :root {}",
    "/*/",
    "/",
    "*",
    "\u{feff}:root { --accent: #f00; }",
    "\0:root\0{\0--brand\0:\0#f00\0;\0}\0",
    ":root { --é: #f00; é: é; 🦀 } 🦀",
    "@import 'a",
    ":root { body { --brand: #f00; } @apply x }",
    ":root {\n  --accent: #eee;\n\u{a0}}",
    ":root {\n  --accent: #eee\n  \u{a0} \n}",
    ":root { \u{b}}",
    ":root { --accent: #eee; \u{2028}",
    "\u{3000}:root\u{3000}{\u{3000}--accent:\u{3000}#eee\u{3000}}\u{3000}",
    ":root { --accent: #eee\\ }",
    ":root { --accent: \"\\",
    ":root { --accent: \"\\\"; }",
];

#[track_caller]
fn sets_only_brand(css: &str) {
    let before = parse(css).theme;
    for dark in [false, true] {
        let new = set_token(css, dark, "brand", "#123456");
        let mut want = before.clone();
        if dark {
            want.dark.brand = hex(0x123456)
        } else {
            want.light.brand = hex(0x123456)
        }
        assert_eq!(parse(&new).theme, want, "{css:?} became {new:?}");
    }
}

#[test]
fn set_token_works_on_broken_text() {
    for css in BROKEN {
        sets_only_brand(css);
        let new = set_token(css, true, "radius", "3px");
        assert_eq!(parse(&new).theme.radius, 3.0, "{css:?} became {new:?}");
    }
}

#[test]
fn set_token_wins_from_every_older_value() {
    for css in [SHADCN_HSL, SHADCN_OKLCH, "\u{feff}:root { --sidebar: #fff; --sidebar-background: #eee; }"] {
        for name in ["sidebar", "brand", "radius", "font-sans"] {
            let value = match name {
                "radius" => "3px",
                "font-sans" => "Aptos",
                _ => "#123456",
            };
            let theme = parse(&set_token(css, false, name, value)).theme;
            match name {
                "sidebar" => assert_eq!(theme.light.sidebar, hex(0x123456)),
                "brand" => assert_eq!(theme.light.brand, hex(0x123456)),
                "radius" => assert_eq!(theme.radius, 3.0),
                _ => assert_eq!(theme.font_sans, "Aptos"),
            }
        }
    }
}

#[test]
fn a_byte_order_mark_does_not_hide_the_first_block() {
    assert_eq!(parse("\u{feff}:root { --brand: #00f; }").theme.light.brand, hex(0x0000ff));
}

#[test]
fn a_megabyte_of_anything_ends_quickly() {
    let pieces = [
        "a",
        "\0",
        "{",
        "}",
        "(",
        "url(",
        "\"",
        "'",
        "\\\"",
        "\"\\'",
        "\\\\\"",
        "url(\\)",
        "\u{a0}",
        "/*",
        "/* */",
        "*/",
        ";",
        "\n",
        "\n--",
        "--a",
        "--a:b;",
        "--brand:",
        "--brand:x;",
        "--brand:#f00;",
        ":root{",
        ".dark{",
        "@layer a{",
        "@media{",
        "🦀",
        "#",
        "1 ",
        "rgb(",
        "/*\"",
        "\"/*",
        "'\"",
        "/* /*",
        "url(\"",
        "--brand:url(x;",
        "\n--brand:(",
        "a{}",
    ];
    let check = |start: &str| {
        for piece in pieces {
            let css = format!("{start}{}", piece.repeat((1 << 20) / piece.len()));
            let began = Instant::now();
            let parsed = parse(&css);
            set_token(&css, true, "brand", "#123456");
            let took = began.elapsed();
            assert!(took < Duration::from_secs(5), "{start}{piece:?} took {took:?}");
            assert!(parsed.problems.iter().all(|p| p.line > 0 && p.text.len() < 300));
        }
    };
    std::thread::scope(|s| {
        for start in ["", ":root{", ":root{--brand:", "/*", "\""] {
            s.spawn(move || check(start));
        }
    });
}

#[test]
fn set_token_works_on_any_mixture() {
    let pieces = [
        ":root",
        ".dark",
        "{",
        "{",
        "}",
        "}",
        ";",
        ";",
        ":",
        "\n",
        "\n",
        " ",
        "--brand",
        "--accent",
        "--brand: #f00;",
        "--accent: #0f0",
        "--primary: #00f;",
        "/*",
        "*/",
        "/",
        "*",
        "\"",
        "'",
        "url(",
        ")",
        "@layer a",
        "@media b",
        "body",
        "é",
        "\0",
        "\r\n",
        "--",
        ":root {",
        ".dark {",
        "\u{a0}",
        "\u{b}",
        "\u{2028}",
        "\u{3000}",
        "\\",
    ];
    let mut seed = 7_u64;
    for _ in 0..40_000 {
        let mut css = String::new();
        for _ in 0..12 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            css += pieces[(seed >> 33) as usize % pieces.len()];
        }
        sets_only_brand(&css);
    }
}
