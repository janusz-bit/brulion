//! The paper document's style sheet (`paperdoc.cpp`'s `styleSheet()`: Qt's CSS subset, the HTML
//! export's light colours), byte for byte; `MONO` stands for the fixed-width font's family.

pub const PAPER_STYLE_SHEET: &str = r##"
body { color: #1f2430; }
h1 { font-size: 19pt; margin-top: 14px; margin-bottom: 8px; }
h1.title { font-size: 22pt; margin-top: 0px; margin-bottom: 6px; }
h2 { font-size: 15.5pt; margin-top: 14px; margin-bottom: 6px; }
h3 { font-size: 13pt; margin-top: 12px; margin-bottom: 4px; }
h4 { font-size: 11.5pt; margin-top: 10px; margin-bottom: 4px; }
h5, h6 { font-size: 10.5pt; margin-top: 8px; margin-bottom: 4px; }
p { margin-top: 0px; margin-bottom: 7px; }
li { margin-bottom: 2px; }
a { color: #2c6aa3; text-decoration: underline; }
.link { color: #2c6aa3; }
.missing { color: #7a5ea3; }
code { font-family: "MONO"; background-color: #f3eee2; }
pre { font-family: "MONO"; font-size: 9pt; background-color: #f3eee2; margin-top: 4px; margin-bottom: 9px; }
blockquote { color: #535a6a; margin-left: 18px; margin-right: 0px; }
.callout { background-color: #f6f2e8; margin-top: 6px; margin-bottom: 8px; }
.callout-title { font-weight: bold; }
.tags { color: #2c6aa3; }
.chip { color: #535a6a; font-size: 9pt; }
.due { color: #2b5f8f; }
.scheduled { color: #6a4f93; }
.reminder { color: #7a4f00; }
.alarm { color: #7a4f00; font-weight: bold; }
.recurrence { color: #2a6e44; }
.prop { color: #535a6a; font-size: 9pt; }
.cancelled { color: #535a6a; text-decoration: line-through; }
.done { color: #535a6a; }
.math { font-family: serif; }
div.math { text-align: center; }
.embed-title { color: #535a6a; font-weight: bold; }
.footnote { color: #535a6a; }
th { font-weight: bold; background-color: #f3eee2; }
.picture { text-align: center; }
"##;
