// The processes that draw the app's pages on Linux: children of the app, which a test can find and
// end without touching anything else.
import fs from 'node:fs';

/** The PIDs of the WebKit web processes among the descendants of the process `root`. */
export function webProcesses(root) {
  const parents = new Map();
  const names = new Map();
  for (const entry of fs.readdirSync('/proc')) {
    if (!/^\d+$/.test(entry)) {
      continue;
    }
    try {
      // "pid (name) state ppid …": the name may hold spaces and brackets, so it ends at the last ')'.
      const stat = fs.readFileSync(`/proc/${entry}/stat`, 'utf8');
      const end = stat.lastIndexOf(')');
      names.set(Number(entry), stat.slice(stat.indexOf('(') + 1, end));
      parents.set(Number(entry), Number(stat.slice(end + 2).split(' ')[1]));
    } catch {
      // Gone since the folder was listed.
    }
  }
  const below = (pid) => {
    for (let at = parents.get(pid); at && at !== 1; at = parents.get(at)) {
      if (at === root) {
        return true;
      }
    }
    return false;
  };
  return [...names].filter(([pid, name]) => name.startsWith('WebKitWebProces') && below(pid)).map(([pid]) => pid);
}
