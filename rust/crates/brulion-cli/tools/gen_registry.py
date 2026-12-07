#!/usr/bin/env python3
"""Writes src/registry/defs.rs: the command registry's descriptors, read from the C++ sources.

brulion-cli's C++ (src/cli/commands_*.cpp, mcpremote.cpp, acphost.cpp, acpagent.cpp, acpusage.cpp)
builds its `Command` descriptors in `add<Family>Commands()` functions. This script runs a small
interpreter of the C++ subset those functions use (calls, brace lists, `+`, `?:`, locals,
`if`/`else`, helper functions and one lambda) and writes what they build as Rust tables, in the
order `registry.cpp` and `commands_meta.cpp` collect them. It is a one-off tool of the move
(docs/RUST.md, Phase 6): once the C++ is deleted, defs.rs is the source of truth and the script goes.

Usage: python3 rust/crates/brulion-cli/tools/gen_registry.py [<repository root>]
"""
import copy
import pathlib
import re
import sys

ROOT = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ".").resolve()
CLI = ROOT / "src" / "cli"

# registry.cpp's order (addMetaCommands adds the remote MCP, ACP host, ACP agent and usage commands
# after `mcp`).
FAMILIES = [
    ("addPageCommands", "commands_pages.cpp"),
    ("addJournalCommands", "commands_journal.cpp"),
    ("addTaskCommands", "commands_tasks.cpp"),
    ("addHabitCommands", "commands_habits.cpp"),
    ("addCommentCommands", "commands_comments.cpp"),
    ("addCalendarCommands", "commands_calendar.cpp"),
    ("addCardCommands", "commands_cards.cpp"),
    ("addGymCommands", "commands_gym.cpp"),
    ("addIndexCommands", "commands_index.cpp"),
    ("addToolCommands", "commands_tools.cpp"),
    ("addExtensionCommands", "commands_extensions.cpp"),
    ("addUriCommands", "commands_uri.cpp"),
    ("addClipCommands", "commands_clip.cpp"),
    ("addPublishCommands", "commands_publish.cpp"),
    ("addImportCommands", "commands_import.cpp"),
    ("addAppCommands", "commands_app.cpp"),
    ("addMetaCommands", "commands_meta.cpp"),
]
AFTER_MCP = [
    ("addRemoteMcpCommands", "mcpremote.cpp"),
    ("addAcpHostCommands", "acphost.cpp"),
    ("addAcpAgentCommands", "acpagent.cpp"),
    ("addAcpUsageCommands", "acpusage.cpp"),
]
# Functions the interpreter looks in another file for.
EXTRA_SOURCES = {"clipInstallArgs": "clipinstall.cpp"}


# ---- tokens ------------------------------------------------------------------------------------

TOKEN = re.compile(
    r"""
    (?P<ws>\s+)
  | (?P<pp>(?<![^\n])[ \t]*\#[^\n]*(?:\\\n[^\n]*)*)
  | (?P<lc>//[^\n]*)
  | (?P<bc>/\*.*?\*/)
  | (?P<raw>u?R"(?P<rd>[^(\s]*)\(.*?\)(?P=rd)"(?:_s)?)
  | (?P<str>u?"(?:[^"\\\n]|\\.)*"(?:_s)?)
  | (?P<chr>u?'(?:[^'\\]|\\.)')
  | (?P<num>\d[\w.']*)
  | (?P<id>[A-Za-z_]\w*)
  | (?P<op>::|->|&&|\|\||==|!=|<=|>=|[{}()\[\];,.=+?:!<>&*|/%~^@$`\\-])
    """,
    re.X | re.S,
)


def tokenize(text):
    out = []
    pos = 0
    while pos < len(text):
        m = TOKEN.match(text, pos)
        if not m:
            raise SyntaxError(f"cannot tokenize at {text[pos:pos+40]!r}")
        pos = m.end()
        kind = m.lastgroup
        if kind in ("ws", "lc", "bc", "pp"):
            continue
        if m.group("raw"):
            out.append(("str", raw_value(m.group("raw"))))
        elif m.group("str"):
            out.append(("str", string_value(m.group("str"))))
        elif m.group("chr"):
            out.append(("chr", m.group("chr")))
        elif m.group("num"):
            out.append(("num", m.group("num")))
        elif m.group("id"):
            out.append(("id", m.group("id")))
        else:
            out.append(("op", m.group("op")))
    return out


ESC = {"a": "\a", "b": "\b", "f": "\f", "v": "\v", "n": "\n", "t": "\t", "r": "\r", "0": "\0", "\\": "\\", '"': '"', "'": "'"}


def string_value(token):
    body = re.match(r'u?"(.*?)"(?:_s)?$', token, re.S).group(1)
    out = []
    i = 0
    while i < len(body):
        c = body[i]
        if c == "\\":
            n = body[i + 1]
            if n == "u":
                out.append(chr(int(body[i + 2 : i + 6], 16)))
                i += 6
                continue
            if n == "x":
                j = i + 2
                while j < len(body) and body[j] in "0123456789abcdefABCDEF":
                    j += 1
                out.append(chr(int(body[i + 2 : j], 16)))
                i = j
                continue
            out.append(ESC.get(n, "\\" + n))
            i += 2
        else:
            out.append(c)
            i += 1
    return "".join(out)


def raw_value(token):
    m = re.match(r'u?R"([^(\s]*)\((.*)\)\1"(?:_s)?$', token, re.S)
    return m.group(2)


# ---- values ------------------------------------------------------------------------------------

class Sym(str):
    """An identifier that names no variable: a handler."""


class Enum(str):
    pass


class Obj(dict):
    """A struct (an Arg, a Command)."""


class Lambda:
    def __init__(self, params, body, scope):
        self.params, self.body, self.scope = params, body, scope


class Function:
    def __init__(self, name, params, body):
        self.name, self.params, self.body = name, params, body


def new_arg():
    return Obj(kind="Arg", name="", type=Enum("String"), help="", required=False, positional=False,
               rest=False, from_stdin=False, values=[])


def new_command():
    return Obj(kind="Command", id="", summary="", help="", args=[], writes=False, destructive=False,
               needs_vault=True, mcp=True, app_control=False, app_chat=False, alias_of="", run="")


FIELDS = {"fromStdin": "from_stdin", "needsVault": "needs_vault", "appControl": "app_control",
          "appChat": "app_chat", "aliasOf": "alias_of"}


# ---- the interpreter ---------------------------------------------------------------------------

class Return(Exception):
    def __init__(self, value):
        self.value = value


class Interp:
    def __init__(self, tokens):
        self.t = tokens
        self.functions = {}
        self.scan_functions()

    # -- finding functions
    def scan_functions(self):
        t = self.t
        depth = 0
        i = 0
        while i < len(t):
            tok = t[i]
            if tok == ("op", "{"):
                depth += 1
            elif tok == ("op", "}"):
                depth -= 1
            # `<type tokens> name ( params ) {` at namespace scope (depth 0 or 1: anonymous namespace)
            if tok[0] == "id" and i + 1 < len(t) and t[i + 1] == ("op", "(") and depth <= 1 and i > 0:
                close = self.match(i + 1)
                if close + 1 < len(t) and t[close + 1] == ("op", "{"):
                    prev = t[i - 1]
                    if prev[0] in ("id",) or prev in (("op", "&"), ("op", ">"), ("op", "*")):
                        name = tok[1]
                        if name not in ("if", "for", "while", "switch", "return") and prev[1] not in (
                            "return", "else", "co_return", "new", "delete"):
                            body_end = self.match(close + 1)
                            self.functions.setdefault(name, Function(name, self.params(self.t[i + 2 : close]),
                                                                     (close + 2, body_end)))
                            i = body_end
                            continue
            i += 1

    def match(self, i):
        t = self.t
        open_, close = t[i][1], {"(": ")", "{": "}", "[": "]"}[t[i][1]]
        depth = 0
        while i < len(t):
            if t[i][0] == "op":
                if t[i][1] == open_:
                    depth += 1
                elif t[i][1] == close:
                    depth -= 1
                    if depth == 0:
                        return i
            i += 1
        raise SyntaxError("unbalanced")

    def params(self, tokens):
        """[(name, default tokens or None)] of a parameter list."""
        out = []
        depth = 0
        cur = []
        for tok in tokens:
            if tok[0] == "op" and tok[1] in "({[<":
                depth += 1
            elif tok[0] == "op" and tok[1] in ")}]>":
                depth -= 1
            if tok == ("op", ",") and depth == 0:
                out.append(cur)
                cur = []
            else:
                cur.append(tok)
        if cur:
            out.append(cur)
        params = []
        for p in out:
            if ("op", "=") in p:
                eq = p.index(("op", "="))
                name = p[eq - 1][1]
                params.append((name, p[eq + 1 :]))
            else:
                params.append((p[-1][1], None))
        return params

    # -- calling
    def call_function(self, fn, args):
        scope = {}
        for k, (name, default) in enumerate(fn.params):
            if k < len(args):
                scope[name] = args[k]
            elif default is not None:
                scope[name] = Parser(self, default, {}).expr()
            else:
                raise SyntaxError(f"{fn.name}: missing argument {name}")
        start, end = fn.body
        try:
            Parser(self, self.t[start:end], scope).block_body()
        except Return as r:
            return r.value
        return None

    def call(self, name, args, scope):
        if name in BUILTINS:
            return BUILTINS[name](*args)
        if name in self.functions:
            return self.call_function(self.functions[name], args)
        raise SyntaxError(f"unknown function {name}")


def option_arg(name, type_, help_, required=False):
    a = new_arg()
    a.update(name=name, type=type_, help=help_, required=bool(required))
    return a


def b_positional(name, type_, help_, required=True, rest=False):
    a = option_arg(name, type_, help_, required)
    a.update(positional=True, rest=bool(rest))
    return a


def b_choice(name, values, help_, positional=False, required=False):
    a = b_positional(name, Enum("Enum"), help_, required) if positional else option_arg(name, Enum("Enum"), help_, required)
    a["values"] = list(values)
    return a


def b_stdinable(arg):
    arg = Obj(arg)
    arg["from_stdin"] = True
    return arg


BUILTINS = {
    "positional": b_positional,
    "option": lambda name, type_, help_, required=False: option_arg(name, type_, help_, required),
    "flag": lambda name, help_: option_arg(name, Enum("Bool"), help_),
    "choice": b_choice,
    "stdinable": b_stdinable,
    "cliText": lambda s: s,
    "QT_TRANSLATE_NOOP": lambda ctx, s: s,
    "QString": lambda s="": s,
    "QStringList": lambda *a: list(a[0]) if a else [],
    "std::move": lambda x: x,
    "Command": new_command,
    "QString::fromLatin1": lambda s: s,
}


class Parser:
    """Parses and runs statements and expressions over a token slice, with a scope."""

    def __init__(self, interp, tokens, scope):
        self.i = interp
        self.t = tokens
        self.p = 0
        self.scope = scope

    # -- helpers
    def peek(self, k=0):
        return self.t[self.p + k] if self.p + k < len(self.t) else ("eof", "")

    def at(self, kind, value=None, k=0):
        tok = self.peek(k)
        return tok[0] == kind and (value is None or tok[1] == value)

    def eat(self, kind, value=None):
        if not self.at(kind, value):
            raise SyntaxError(f"expected {value or kind}, got {self.peek()} near {self.t[max(0,self.p-6):self.p+6]}")
        tok = self.t[self.p]
        self.p += 1
        return tok

    def accept(self, kind, value=None):
        if self.at(kind, value):
            self.p += 1
            return True
        return False

    def skip_balanced(self):
        """Skips a (…), {…} or […] group starting at the current token."""
        open_ = self.peek()[1]
        close = {"(": ")", "{": "}", "[": "]"}[open_]
        depth = 0
        while True:
            tok = self.t[self.p]
            self.p += 1
            if tok[0] == "op":
                if tok[1] == open_:
                    depth += 1
                elif tok[1] == close:
                    depth -= 1
                    if depth == 0:
                        return

    # -- statements
    def block_body(self):
        while self.p < len(self.t):
            self.statement()

    def block(self):
        self.eat("op", "{")
        while not self.at("op", "}"):
            self.statement()
        self.eat("op", "}")

    def statement(self):
        if self.at("op", "{"):
            return self.block()
        if self.at("op", ";"):
            self.p += 1
            return
        if self.at("id", "return"):
            self.p += 1
            value = None if self.at("op", ";") else self.expr()
            self.eat("op", ";")
            raise Return(value)
        if self.at("id", "if"):
            self.p += 1
            self.eat("op", "(")
            cond = self.expr()
            self.eat("op", ")")
            if cond:
                self.statement()
                if self.at("id", "else"):
                    self.p += 1
                    self.skip_statement()
            else:
                self.skip_statement()
                if self.at("id", "else"):
                    self.p += 1
                    self.statement()
            return
        if self.at("id", "const") and self.at("id", "struct", 1):
            # const struct { const char *a; … } name[] = {{…}, …};
            self.p += 2
            start = self.p + 1
            self.skip_balanced()
            fields = []
            for decl in split_statements(self.t[start : self.p - 1]):
                fields.append(decl[-1][1])
            name = self.eat("id")[1]
            self.eat("op", "[")
            self.eat("op", "]")
            self.eat("op", "=")
            rows = self.brace_rows()
            self.eat("op", ";")
            self.scope[name] = [Obj(zip(fields, row)) for row in rows]
            return
        if self.at("id", "for"):
            self.p += 1
            self.eat("op", "(")
            while not self.at("op", ":"):
                self.p += 1
            var = self.t[self.p - 1][1]
            self.p += 1
            seq = self.deref(self.expr())
            self.eat("op", ")")
            body_start = self.p
            self.skip_statement()
            body = self.t[body_start : self.p]
            for item in seq:
                scope = self.scope
                scope[var] = item
                Parser(self.i, body, scope).statement()
            return
        # a declaration: [const] Type[<…>] [&] name (= expr | {…} | ;)
        decl = self.try_declaration()
        if decl:
            return
        value = self.expr()
        if self.at("op", "="):
            raise SyntaxError("assignment handled in expr")
        self.eat("op", ";")

    def skip_statement(self):
        if self.at("op", "{"):
            self.skip_balanced()
            return
        if self.at("id", "if"):
            self.p += 1
            self.skip_balanced()
            self.skip_statement()
            if self.at("id", "else"):
                self.p += 1
                self.skip_statement()
            return
        while not self.at("op", ";"):
            if self.at("op", "(") or self.at("op", "{") or self.at("op", "["):
                self.skip_balanced()
            else:
                self.p += 1
        self.p += 1

    TYPES = {"Arg", "Command", "QList", "QStringList", "QString", "bool", "int", "auto", "QJsonObject", "const", "static"}

    def try_declaration(self):
        save = self.p
        p = self.p
        while self.t[p] in (("id", "const"), ("id", "static")):
            p += 1
        if self.t[p][0] != "id" or self.t[p][1] not in self.TYPES:
            return False
        type_name = self.t[p][1]
        p += 1
        if self.t[p] == ("op", "<"):
            while self.t[p] != ("op", ">"):
                p += 1
            p += 1
        while self.t[p] in (("op", "&"), ("op", "*")):
            p += 1
        if self.t[p][0] != "id":
            return False
        name = self.t[p][1]
        p += 1
        if self.t[p] not in (("op", "="), ("op", "{"), ("op", ";")):
            return False
        self.p = p
        if self.accept("op", ";"):
            value = {"Arg": new_arg, "Command": new_command}.get(type_name, lambda: [] if "List" in type_name else None)()
        elif self.at("op", "{"):
            value = self.brace_list()
            self.eat("op", ";")
        else:
            self.eat("op", "=")
            value = copy.deepcopy(self.deref(self.expr()))
            self.eat("op", ";")
        self.scope[name] = value
        return True

    # -- expressions
    def expr(self):
        lhs = self.ternary()
        if self.at("op", "<") and self.at("op", "<", 1):
            self.p += 2
            rhs = self.deref(self.ternary())
            self.deref(lhs).append(copy.deepcopy(rhs))
            return lhs
        if self.at("op", "+") and self.at("op", "=", 1):
            self.p += 2
            rhs = self.deref(self.ternary())
            self.deref(lhs).extend(copy.deepcopy(rhs))
            return lhs
        if self.at("op", "=") :
            self.p += 1
            rhs = self.expr()
            self.assign(lhs, rhs)
            return rhs
        return lhs

    def assign(self, ref, value):
        if isinstance(ref, tuple) and ref[0] == "var":
            self.scope[ref[1]] = value
            return
        kind, target, field = ref
        if kind != "ref":
            raise SyntaxError("not assignable")
        field = FIELDS.get(field, field)
        target[field] = copy.deepcopy(value) if field == "args" else value

    def ternary(self):
        cond = self.logical()
        if self.accept("op", "?"):
            a = self.expr()
            self.eat("op", ":")
            b = self.expr()
            return a if cond else b
        return cond

    def logical(self):
        v = self.unary_add()
        while self.at("op", "&&") or self.at("op", "||"):
            op = self.eat("op")[1]
            r = self.unary_add()
            v = (v and r) if op == "&&" else (v or r)
        return v

    def unary_add(self):
        v = self.unary()
        while self.at("op", "+") and not self.at("op", "=", 1):
            self.p += 1
            r = self.unary()
            if isinstance(v, list):
                v = v + list(r)
            else:
                v = v + r
        return v

    def unary(self):
        if self.accept("op", "!"):
            return not self.unary()
        v = self.postfix()
        return v

    def deref(self, v):
        if isinstance(v, tuple) and v and v[0] == "ref":
            return v[1][FIELDS.get(v[2], v[2])]
        return v

    def postfix(self):
        v = self.primary()
        while True:
            if self.at("op", "."):
                self.p += 1
                name = self.eat("id")[1]
                if self.at("op", "("):
                    args = self.arguments()
                    v = self.method(self.deref(v), name, args)
                else:
                    v = ("ref", self.deref(v), name)
            elif self.at("op", "["):
                self.p += 1
                index = self.deref(self.expr())
                self.eat("op", "]")
                v = self.deref(v)[index]
            else:
                break
        return v

    def method(self, obj, name, args):
        if name == "append":
            obj.append(copy.deepcopy(args[0]))
            return None
        if name == "words":
            return obj["id"].split(".")
        raise SyntaxError(f"method {name}")

    def arguments(self):
        self.eat("op", "(")
        args = []
        while not self.at("op", ")"):
            args.append(self.deref(self.expr()))
            if not self.accept("op", ","):
                break
        self.eat("op", ")")
        return args

    def brace_rows(self):
        self.eat("op", "{")
        rows = []
        while not self.at("op", "}"):
            rows.append(self.brace_list())
            if not self.accept("op", ","):
                break
        self.eat("op", "}")
        return rows

    def brace_list(self):
        self.eat("op", "{")
        items = []
        while not self.at("op", "}"):
            items.append(self.deref(self.expr()))
            if not self.accept("op", ","):
                break
        self.eat("op", "}")
        return items

    def primary(self):
        tok = self.peek()
        if tok[0] == "str":
            s = ""
            while self.at("str"):
                s += self.eat("str")[1]
            return s
        if tok[0] == "num":
            self.p += 1
            return int(tok[1]) if tok[1].isdigit() else tok[1]
        if tok == ("op", "("):
            self.p += 1
            v = self.expr()
            self.eat("op", ")")
            return v
        if tok == ("op", "{"):
            return self.brace_list()
        if tok[0] == "id":
            name = tok[1]
            self.p += 1
            if name in ("true", "false"):
                return name == "true"
            if name == "nullptr":
                return None
            # qualified: ArgType::X, Qt::…, std::move
            while self.at("op", "::"):
                self.p += 1
                name += "::" + self.eat("id")[1]
            if name.startswith("ArgType::"):
                return Enum(name.split("::")[1])
            if name in ("QList", "std::vector") and self.at("op", "<"):
                while not self.at("op", ">"):
                    self.p += 1
                self.p += 1
                if self.at("op", "{"):
                    return self.brace_list()
                self.arguments()
                return []
            if name == "QStringList" and self.at("op", "{"):
                return self.brace_list()
            if name == "QString" and self.at("op", "{"):
                return "".join(self.brace_list())
            if name == "Command" and self.at("op", "{"):
                self.brace_list()
                return new_command()
            if self.at("op", "["):
                raise SyntaxError("subscript")
            if self.at("op", "("):
                # a lambda variable or a function
                value = self.scope.get(name)
                args = self.arguments()
                if isinstance(value, Lambda):
                    return self.call_lambda(value, args)
                return self.i.call(name, args, self.scope)
            if name in self.scope:
                if self.at("op", "="):
                    return ("var", name)
                return self.reference(name)
            return Sym(name)
        if tok == ("op", "["):
            lam = self.lambda_()
            if self.at("op", "("):
                return self.call_lambda(lam, self.arguments())
            return lam
        raise SyntaxError(f"unexpected {tok} near {self.t[max(0, self.p-8):self.p+8]}")

    def reference(self, name):
        value = self.scope[name]
        if isinstance(value, Obj):
            return value
        return value

    def lambda_(self):
        self.skip_balanced()  # captures
        params = []
        if self.at("op", "("):
            start = self.p + 1
            self.skip_balanced()
            params = self.i.params(self.t[start : self.p - 1])
        while not self.at("op", "{"):
            self.p += 1
        start = self.p + 1
        self.skip_balanced()
        return Lambda(params, self.t[start : self.p - 1], dict(self.scope))

    def call_lambda(self, lam, args):
        scope = dict(lam.scope)
        for (name, _), value in zip(lam.params, args):
            scope[name] = value
        try:
            Parser(self.i, lam.body, scope).block_body()
        except Return as r:
            return r.value
        return None


# Assignments to a struct's field need the struct, not a copy: `c.writes = true` where c is a Command
# held in the scope. Parser.postfix returns ("ref", obj, field) for a member; `expr` assigns through it.


IMPORTERS = ["obsidian", "logseq", "notion", "evernote", "keep", "onenote", "applenotes", "mstodo", "todoist",
             "joplin", "simplenote", "roam", "trilium", "bear", "airtable", "markdown", "html", "csv", "ics"]


def prepare(text):
    # io::importers() (src/core/io/importer.cpp's registry, in its order)
    return re.sub(r"for \(const io::Importer \*i : io::importers\(\)\)\s*ids\.append\(i->id\(\)\);",
                  "ids = QStringList{" + ", ".join(f'"{i}"' for i in IMPORTERS) + "};", text)


def evaluate_family(function, source_files):
    source_files = [(n, prepare(t)) for n, t in source_files]
    tokens = tokenize(source_files[0][1])
    for _, text in source_files[1:]:
        tokens = tokenize(text) + tokens  # helpers of other files come first
    interp = Interp(tokens)
    # the add<Family>Commands function
    for k, tok in enumerate(tokens):
        if tok == ("id", function) and tokens[k + 1] == ("op", "(") and tokens[interp.match(k + 1) + 1] == ("op", "{"):
            start = interp.match(k + 1) + 2
            end = interp.match(interp.match(k + 1) + 1)
            break
    else:
        raise SyntaxError(f"{function} not found")
    out = []
    scope = {"out": out}
    body_tokens = tokens[start:end]
    periods = None
    if function == "addJournalCommands":
        # The weekly and monthly notes: a table and a loop over it (expanded below).
        cut = body_tokens.index(("id", "struct"))
        rest = body_tokens[cut:]
        body_tokens = body_tokens[:cut]
        eq = rest.index(("op", "="))
        periods = Parser(interp, rest[eq + 1 :], {}).brace_list()
    parser = Parser(interp, body_tokens, scope)
    # `addMetaCommands` ends with calls of the other families: skip them (collected separately).
    body = [t for t in tokens[start:end]]
    parser.block_body_skipping = True
    try:
        parser.t = strip_family_calls(parser.t)
        parser.block_body()
    except Return:
        pass
    if periods is not None:
        text = scope["text"]
        for _period, word, when_help, read, path, append, append_help, when_option in periods:
            when = b_positional("when", Enum("String"), when_help, False, True)
            c = new_command(); c.update(id=word + ".read", summary=read, args=[when]); out.append(c)
            c = new_command(); c.update(id=word + ".path", summary=path, args=[when]); out.append(c)
            c = new_command(); c.update(id=word + ".append", summary=append, help=append_help, writes=True,
                                        args=[text, option_arg("when", Enum("String"), when_option)]); out.append(c)
    return out


def strip_family_calls(tokens):
    """Removes `addXxxCommands(out);` calls (a family collecting others)."""
    out = []
    i = 0
    while i < len(tokens):
        if (tokens[i][0] == "id" and re.fullmatch(r"add\w+Commands", tokens[i][1]) and tokens[i + 1] == ("op", "(")):
            while tokens[i] != ("op", ";"):
                i += 1
            i += 1
            continue
        out.append(tokens[i])
        i += 1
    return out


def split_statements(tokens):
    out, cur = [], []
    for tok in tokens:
        if tok == ("op", ";"):
            if cur:
                out.append(cur)
            cur = []
        else:
            cur.append(tok)
    return out


# ---- Rust output -------------------------------------------------------------------------------

def rs(s):
    out = ['"']
    for c in s:
        if c == "\\":
            out.append("\\\\")
        elif c == '"':
            out.append('\\"')
        elif c == "\n":
            out.append("\\n")
        elif c == "\r":
            out.append("\\r")
        elif c == "\t":
            out.append("\\t")
        elif c == "\0":
            out.append("\\0")
        else:
            out.append(c)
    out.append('"')
    return "".join(out)


def rs_bool(b):
    return "true" if b else "false"


def rs_arg(a):
    values = "&[" + ", ".join(rs(v) for v in a["values"]) + "]"
    return (
        f"ArgDef {{ name: {rs(a['name'])}, ty: ArgType::{a['type']}, help: {rs(a['help'])}, "
        f"required: {rs_bool(a['required'])}, positional: {rs_bool(a['positional'])}, rest: {rs_bool(a['rest'])}, "
        f"from_stdin: {rs_bool(a['from_stdin'])}, values: {values} }}"
    )


def rs_command(c):
    args = "&[" + ", ".join(rs_arg(a) for a in c["args"]) + "]"
    return (
        f"CommandDef {{ id: {rs(c['id'])}, summary: {rs(c['summary'])}, help: {rs(c['help'] or '')}, args: {args}, "
        f"writes: {rs_bool(c['writes'])}, destructive: {rs_bool(c['destructive'])}, "
        f"needs_vault: {rs_bool(c['needs_vault'])}, mcp: {rs_bool(c['mcp'])}, "
        f"app_control: {rs_bool(c['app_control'])}, app_chat: {rs_bool(c['app_chat'])}, "
        f"alias_of: {rs(c['alias_of'] or '')} }}"
    )


def main():
    commands = []
    families = FAMILIES + AFTER_MCP
    for function, name in families:
        sources = [(name, (CLI / name).read_text(encoding="utf-8"))]
        # helper functions another file defines (clip install's arguments)
        for helper, other in EXTRA_SOURCES.items():
            sources.append((other, (CLI / other).read_text(encoding="utf-8")))
        found = evaluate_family(function, sources)
        found = [c for c in found if isinstance(c, Obj) and c.get("kind") == "Command"]
        if function == "addMetaCommands":
            # the families after `mcp`
            commands.extend(found)
            continue
        commands.extend(found)
    # the families after `mcp` come right after it
    meta_at = next(k for k, c in enumerate(commands) if c["id"] == "mcp")
    tail = []
    for function, name in AFTER_MCP:
        sources = [(name, (CLI / name).read_text(encoding="utf-8"))]
        tail.extend(c for c in evaluate_family(function, sources) if c.get("kind") == "Command")
    # AFTER_MCP were evaluated twice above (families list): drop the first pass's copies
    seen = set()
    unique = []
    for c in commands:
        if c["id"] in seen:
            continue
        seen.add(c["id"])
        unique.append(c)
    commands = unique
    ids = {c["id"] for c in commands}
    insert = [c for c in tail if c["id"] not in ids]
    commands = commands[: meta_at + 1] + insert + commands[meta_at + 1 :]
    # the ids of the tail families come after `mcp` and before the rest of meta's own commands (none)
    lines = [
        "// Generated by tools/gen_registry.py from src/cli/*.cpp (docs/RUST.md Phase 6): the command",
        "// registry's descriptors, in registry.cpp's order. Do not edit by hand: change the generator's",
        "// input, or (once the C++ is gone) this file.",
        "",
        "use super::{ArgDef, ArgType, CommandDef};",
        "",
        "pub(super) static COMMANDS: &[CommandDef] = &[",
    ]
    for c in commands:
        lines.append("    " + rs_command(c) + ",")
    lines.append("];")
    dest = ROOT / "rust" / "crates" / "brulion-cli" / "src" / "registry" / "defs.rs"
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"{len(commands)} commands -> {dest}")


if __name__ == "__main__":
    main()
