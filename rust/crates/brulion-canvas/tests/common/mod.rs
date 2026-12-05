//! Canvas files as their writers make them (`tests/core/canvas/fixtures.h`, written by
//! `oracle/fixtures_to_rust.py`): Obsidian, the spec's sample, a pretty-printed file, Obsidian
//! with the Advanced Canvas plugin, a BOM with CRLF, escapes.
#![allow(dead_code)]

pub fn obsidian() -> &'static str {
    r##"{
	"nodes":[
		{"id":"5b4c2f0e9a1d3c7e","type":"group","x":-420,"y":-320,"width":1380,"height":660,"label":"Remont kuchni"},
		{"id":"a1b2c3d4e5f60718","type":"text","text":"# Plan\n\n- [ ] zamówić płytki\n- kupić **farbę** do łazienki\n\nZobacz [[Budżet domowy]] i #remont","x":-400,"y":-280,"width":320,"height":240,"color":"4"},
		{"id":"0f1e2d3c4b5a6978","type":"file","file":"Projekty/Kuchnia.md","x":-40,"y":-280,"width":400,"height":400},
		{"id":"1122334455667788","type":"file","file":"Projekty/Kuchnia.md","subpath":"#Szafki","x":-40,"y":160,"width":400,"height":140,"color":"#ff8800"},
		{"id":"99aabbccddeeff00","type":"file","file":"assets/płytki.jpg","x":-400,"y":0,"width":320,"height":240},
		{"id":"abcdefabcdefabcd","type":"link","url":"https://example.com/żółw","x":520,"y":-280,"width":400,"height":200}
	],
	"edges":[
		{"id":"e1e1e1e1e1e1e1e1","fromNode":"a1b2c3d4e5f60718","fromSide":"right","toNode":"0f1e2d3c4b5a6978","toSide":"left","label":"szczegóły"},
		{"id":"e2e2e2e2e2e2e2e2","fromNode":"0f1e2d3c4b5a6978","fromSide":"bottom","toNode":"1122334455667788","toSide":"top","toEnd":"none","color":"2"},
		{"id":"e3e3e3e3e3e3e3e3","fromNode":"99aabbccddeeff00","fromSide":"top","fromEnd":"arrow","toNode":"a1b2c3d4e5f60718","toSide":"bottom"}
	]
}"##
}

pub fn spec_sample() -> &'static str {
    r##"{
	"nodes":[
		{"id":"754a8ef995f366bc","type":"group","x":-300,"y":-460,"width":610,"height":200,"label":"JSON Canvas"},
		{"id":"8132d4d894c80022","type":"file","file":"readme.md","x":-280,"y":-200,"width":570,"height":560,"color":"6"},
		{"id":"7efdbbe0c4742315","type":"file","file":"_site/logo.svg","x":-280,"y":-440,"width":217,"height":80},
		{"id":"59e896bc8da20699","type":"text","text":"Learn more:\n\n- [Apps](/docs/apps.md)\n- [Spec](spec/1.0.md)\n- [Github](https://github.com/obsidianmd/jsoncanvas)","x":40,"y":-440,"width":250,"height":160},
		{"id":"0ba565e7f30e0652","type":"file","file":"spec/1.0.md","x":360,"y":-400,"width":400,"height":400}
	],
	"edges":[
		{"id":"6fa11ab87f90b8af","fromNode":"7efdbbe0c4742315","fromSide":"right","toNode":"59e896bc8da20699","toSide":"left"}
	]
}
"##
}

pub fn pretty() -> &'static str {
    r##"{
  "nodes": [
    {
      "id": "t1",
      "type": "text",
      "text": "Zażółć gęślą jaźń",
      "x": 0,
      "y": 0,
      "width": 250,
      "height": 60
    },
    {
      "id": "t2",
      "type": "text",
      "text": "Druga karta",
      "x": 400,
      "y": 0,
      "width": 250,
      "height": 60,
      "color": "1"
    }
  ],
  "edges": [
    {
      "id": "e1",
      "fromNode": "t1",
      "toNode": "t2"
    }
  ]
}
"##
}

pub fn advanced() -> &'static str {
    r##"{
	"metadata":{"version":"1.0-1.0","frontmatter":{"tags":["projekt"]},"startNode":"n1"},
	"nodes":[
		{"id":"n1","type":"text","text":"Start","styleAttributes":{"shape":"pill","border":"dashed"},"x":0,"y":0,"width":200,"height":80,"zIndex":3},
		{"id":"n2","type":"file","file":"Inny.canvas","portalToFile":"Inny.canvas","styleAttributes":{},"x":300,"y":0,"width":600,"height":400},
		{"id":"n3","type":"diagram","text":"(typ, którego Brulion nie zna)","x":0,"y":200,"width":200,"height":100}
	],
	"edges":[
		{"id":"x1","styleAttributes":{"path":"dotted","pathfindingMethod":"square"},"fromNode":"n1","fromSide":"right","toNode":"n2","toSide":"left"}
	]
}"##
}

pub fn escaped() -> &'static str {
    r##"{"nodes":[{"id":"q","type":"text","text":"\"cudzysłów\" \\ \/ \t\n\u0105 \ud83d\ude00 \ud800","x":0,"y":0,"width":10,"height":10}]}"##
}

pub fn escaped_short() -> &'static str {
    r##"{"nodes":[{"id":"q","type":"text","text":"\"a\" \\ \/ \t\n\u0105 \ud83d\ude00","x":0,"y":0,"width":10,"height":10}]}"##
}

pub fn escaped_written() -> &'static str {
    r##"{"nodes":[{"id":"q","type":"text","text":"\"b\" \\ \t\nżółw 😀","x":0,"y":0,"width":10,"height":10}]}"##
}

pub fn crlf_bom() -> &'static str {
    "\u{FEFF}{\r\n  \"nodes\": [\r\n    {\"id\": \"a\", \"type\": \"text\", \"text\": \"ą\", \"x\": 1, \"y\": 2, \"width\": 250, \"height\": 60}\r\n  ],\r\n  \"edges\": []\r\n}\r\n"
}
