//! The static text of the HTML site: its style sheet and the search box's script, byte for byte as
//! `export_html.cpp` has them.

/// `style.css` of the site (and the `<style>` of the single document).
pub const STYLE_SHEET: &str = r##":root{--fg:#1f2430;--muted:#535a6a;--bg:#fbf9f4;--card:#fff;--line:#e4dfd3;--link:#2c6aa3;--missing:#7a5ea3;
--code:#f3eee2;--mark:#f2b33d55;--chip:#0f1f2410;--due:#2b5f8f;--sched:#6a4f93;--rem:#7a4f00;--rec:#2a6e44}
@media (prefers-color-scheme:dark){:root{--fg:#e6e3dc;--muted:#a8a395;--bg:#1b1d22;--card:#23262d;--line:#3a3d45;
--link:#8ab8e6;--missing:#b9a2e0;--code:#2c2f36;--mark:#f2b33d44;--chip:#ffffff14;--due:#8ab8e6;--sched:#c2a8ea;
--rem:#f2c26b;--rec:#8fd3a8}}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.6 system-ui,-apple-system,"Segoe UI",Roboto,Ubuntu,sans-serif}
header,main,footer{max-width:48rem;margin:0 auto;padding:0 1rem}
header{padding-top:1rem;color:var(--muted);font-size:.9rem}
header a{color:var(--muted)}
footer{padding:2rem 1rem;color:var(--muted);font-size:.8rem}
a{color:var(--link)}
.missing{color:var(--missing);border-bottom:1px dashed var(--missing)}
h1.title{margin-bottom:.25rem}
code,pre{font-family:ui-monospace,"SF Mono",Menlo,Consolas,monospace;font-size:.9em;background:var(--code);border-radius:4px}
code{padding:.1em .3em}
pre{padding:.75rem 1rem;overflow:auto}
pre code{padding:0;background:none}
div.math,.math.display{display:block;margin:1rem 0;text-align:center}
figure.mermaid{margin:1rem 0;text-align:center;overflow-x:auto}
figure.mermaid svg{max-width:100%;height:auto}
figure.mermaid details{margin-top:.25rem;text-align:left;font-size:.85rem;color:var(--muted)}
figure.mermaid summary{cursor:pointer}
mark{background:var(--mark);color:inherit}
blockquote{margin:1rem 0;padding:.25rem 1rem;border-left:3px solid var(--line);color:var(--muted)}
.callout{margin:1rem 0;padding:.5rem 1rem;border:1px solid var(--line);border-left:4px solid var(--link);border-radius:6px;background:var(--card)}
.callout-title{font-weight:600;cursor:pointer}
.callout-warning,.callout-caution,.callout-attention{border-left-color:#d9822b}
.callout-danger,.callout-error,.callout-failure,.callout-fail,.callout-missing,.callout-bug{border-left-color:#b23c31}
.callout-tip,.callout-hint,.callout-important,.callout-success,.callout-check,.callout-done{border-left-color:var(--rec)}
.callout-abstract,.callout-summary,.callout-tldr,.callout-info,.callout-todo{border-left-color:var(--link)}
.callout-question,.callout-help,.callout-faq{border-left-color:var(--rem)}
.callout-example{border-left-color:var(--sched)}
.callout-quote,.callout-cite{border-left-color:var(--muted)}
table{border-collapse:collapse;margin:1rem 0}
th,td{border:1px solid var(--line);padding:.3rem .6rem}
ul,ol{padding-left:1.5rem}
li.task{list-style:none;margin-left:-1.3rem}
li.done>input+*,li.cancelled{color:var(--muted)}
li.cancelled{text-decoration:line-through}
.chip{display:inline-block;padding:0 .4em;border-radius:1em;background:var(--chip);font-size:.85em;white-space:nowrap}
.chip.due{color:var(--due)}.chip.scheduled{color:var(--sched)}.chip.reminder,.chip.alarm{color:var(--rem)}.chip.recurrence{color:var(--rec)}
.chip.alarm{font-weight:600}
.tag{color:var(--link);background:var(--chip);padding:0 .3em;border-radius:4px;text-decoration:none}
.tags{margin:.25rem 0 1rem}
.meta{margin-left:.25rem}
.prop .key{color:var(--muted)}
.prop .key::after{content:":"}
.embed{margin:1rem 0;padding:.5rem 1rem;border:1px solid var(--line);border-radius:6px;background:var(--card)}
.x-embed{margin:1rem 0;padding:.75rem 1rem;border:1px solid var(--line);border-radius:10px;background:var(--card)}
.x-embed-head{display:flex;align-items:center;gap:.5rem;margin-bottom:.4rem;font-size:.9rem}
.x-embed-author{font-weight:600}
.x-embed-handle,.x-embed-date{color:var(--muted);font-size:.85rem}
.x-embed-body p{margin:.4rem 0}
.x-embed-foot{display:flex;align-items:center;justify-content:space-between;gap:.75rem;margin-top:.55rem;font-size:.85rem}
.youtube-embed{margin:1rem 0;padding:.75rem 1rem;border:1px solid var(--line);border-radius:10px;background:var(--card)}
.youtube-embed-head{display:flex;align-items:center;gap:.5rem;margin-bottom:.4rem;font-size:.9rem}
.youtube-embed-title{font-weight:600}
.youtube-embed-meta{color:var(--muted);font-size:.85rem}
.youtube-embed-foot{display:flex;align-items:center;justify-content:space-between;gap:.75rem;margin-top:.55rem;font-size:.85rem}
.media-embed{margin:1rem 0;padding:.75rem 1rem;border:1px solid var(--line);border-radius:10px;background:var(--card)}
.media-embed-head{display:flex;align-items:center;gap:.5rem;margin-bottom:.4rem;font-size:.9rem}
.media-embed-badge{color:var(--muted);font-size:.75rem;font-weight:600;padding:.1rem .4rem;border:1px solid var(--line);border-radius:999px}
.media-embed-title{font-weight:600}
.media-embed-meta{color:var(--muted);font-size:.85rem}
.media-embed-foot{display:flex;align-items:center;justify-content:space-between;gap:.75rem;margin-top:.55rem;font-size:.85rem}
.social-embed{margin:1rem 0;padding:.75rem 1rem;border:1px solid var(--line);border-radius:10px;background:var(--card)}
.social-embed-head{display:flex;flex-wrap:wrap;align-items:center;gap:.5rem;margin-bottom:.4rem;font-size:.9rem}
.social-embed-badge{color:var(--muted);font-size:.75rem;font-weight:600;padding:.1rem .4rem;border:1px solid var(--line);border-radius:999px}
.social-embed-author,.social-embed-title{font-weight:600}
.social-embed-title{margin:.25rem 0}
.social-embed-handle,.social-embed-meta{color:var(--muted);font-size:.85rem}
.social-embed-body p{margin:.4rem 0}
.social-embed-foot{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:.75rem;margin-top:.55rem;font-size:.85rem}
.backlinks{margin-top:3rem;padding-top:1rem;border-top:1px solid var(--line)}
.backlinks li{margin-bottom:.5rem}
.excerpt{display:block;color:var(--muted);font-size:.9rem}
img,video{max-width:100%;height:auto}
nav.toc ul{columns:2}
section.note{margin-top:3rem;padding-top:1rem;border-top:1px solid var(--line)}
header{display:flex;flex-wrap:wrap;gap:.5rem 1rem;align-items:center;justify-content:space-between}
form.search{position:relative;flex:1 1 12rem;max-width:20rem}
form.search input{width:100%;font:inherit;padding:.3rem .6rem;border:1px solid var(--line);border-radius:6px;background:var(--card);color:var(--fg)}
ol.search-results{position:absolute;z-index:10;right:0;left:0;margin:.25rem 0 0;padding:.25rem 0;list-style:none;max-height:70vh;overflow:auto;
background:var(--card);border:1px solid var(--line);border-radius:6px;box-shadow:0 4px 16px #0002}
ol.search-results li{padding:.35rem .75rem}
ol.search-results li.none{color:var(--muted)}
ol.search-results small{display:block;color:var(--muted)}
[hidden]{display:none!important}
"##;

/// `search.js` of the site (`HtmlSiteOptions::search`).
pub const SEARCH_SCRIPT: &str = r##"(function(){
"use strict";
var me=document.currentScript,root=(me&&me.getAttribute("data-root"))||"";
var input=document.getElementById("search"),list=document.getElementById("search-results");
if(!input||!list)return;
var asked=false;
function fold(t){return String(t).toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g,"").replace(/\u0142/g,"l");}
function load(){if(asked)return;asked=true;var e=document.createElement("script");e.src=root+"search-index.js";e.onload=run;document.head.appendChild(e);}
function item(cls,text){var li=document.createElement("li");if(cls)li.className=cls;if(text)li.textContent=text;return li;}
function run(){
var data=window.brulionSearch;if(!data)return;
var q=fold(input.value).trim();list.textContent="";
if(!q){list.hidden=true;return;}
var words=q.split(/\s+/),hits=[];
for(var i=0;i<data.pages.length;i++){
var p=data.pages[i];if(p.ft===undefined){p.ft=fold(p.t);p.fx=fold(p.x||"");}
var score=0;
for(var j=0;j<words.length;j++){var t=p.ft.indexOf(words[j])>=0,x=p.fx.indexOf(words[j])>=0;if(!t&&!x){score=-1;break;}score+=t?10:1;}
if(score>0)hits.push([score,p]);}
hits.sort(function(a,b){return b[0]-a[0]||(a[1].t<b[1].t?-1:a[1].t>b[1].t?1:0);});
for(var k=0;k<hits.length&&k<30;k++){
var page=hits[k][1],li=item("",""),a=document.createElement("a");
a.href=root+page.u;a.textContent=page.t;li.appendChild(a);
var at=page.fx.indexOf(words[0]);
if(at<0&&page.p){var f=document.createElement("small");f.textContent=page.p;li.appendChild(f);}
if(at>=0){var from=Math.max(0,at-40),s=document.createElement("small");
s.textContent=(from>0?"\u2026":"")+page.x.substr(from,160)+(from+160<page.x.length?"\u2026":"");li.appendChild(s);}
list.appendChild(li);}
if(!hits.length)list.appendChild(item("none",data.none));
list.hidden=false;}
input.addEventListener("focus",load);
input.addEventListener("input",function(){if(window.brulionSearch)run();else load();});
input.addEventListener("keydown",function(e){if(e.key==="Escape"){input.value="";run();}});
if(input.form)input.form.addEventListener("submit",function(e){e.preventDefault();var a=list.querySelector("a");if(a)location.href=a.href;});
document.addEventListener("click",function(e){if(!list.contains(e.target)&&e.target!==input)list.hidden=true;});
})();
"##;
