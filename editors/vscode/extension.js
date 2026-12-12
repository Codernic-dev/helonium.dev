// Copyright (c) Tadeop. All rights reserved.
// Zero-dependency Helonium v2.0 VS Code / Cursor / Antigravity IDE extension (`helo lsp` stdio JSON-RPC client).

const vscode = require('vscode');
const cp = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');

class HeloLspClient {
  constructor(binPath, output, onDiagnostics) {
    this.binPath = binPath;
    this.output = output;
    this.onDiagnostics = onDiagnostics;
    this.proc = null;
    this.nextId = 1;
    this.pending = new Map();
    this.buf = Buffer.alloc(0);
    this.started = false;
  }

  start() {
    if (this.proc) return true;
    try {
      this.proc = cp.spawn(this.binPath, ['lsp'], { stdio: ['pipe', 'pipe', 'pipe'] });
    } catch (err) {
      this.output.appendLine(`[helo lsp] failed to spawn "${this.binPath}": ${err.message}`);
      return false;
    }
    this.proc.stdout.on('data', (chunk) => this._onData(chunk));
    this.proc.stderr.on('data', (chunk) => this.output.appendLine(`[helo lsp stderr] ${chunk.toString('utf8')}`));
    this.proc.on('error', (err) => this.output.appendLine(`[helo lsp error] ${err.message}`));
    this.proc.on('exit', (code) => {
      this.output.appendLine(`[helo lsp] exited with code ${code}`);
      this.proc = null;
      this.started = false;
      for (const [, entry] of this.pending) entry.resolve(null);
      this.pending.clear();
    });
    this.request('initialize', { processId: process.pid, rootUri: null, capabilities: {} })
      .then(() => {
        this.notify('initialized', {});
        this.started = true;
      })
      .catch(() => {});
    return true;
  }

  stop() {
    if (!this.proc) return;
    try {
      this.notify('shutdown', null);
      this.notify('exit', null);
      this.proc.kill();
    } catch (_) {}
    this.proc = null;
  }

  _send(payload) {
    if (!this.proc || !this.proc.stdin.writable) return;
    const body = Buffer.from(JSON.stringify(payload), 'utf8');
    const header = Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, 'ascii');
    this.proc.stdin.write(Buffer.concat([header, body]));
  }

  notify(method, params) {
    this._send({ jsonrpc: '2.0', method, params });
  }

  request(method, params) {
    if (!this.proc) return Promise.resolve(null);
    const id = this.nextId++;
    return new Promise((resolve) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        resolve(null);
      }, 3000);
      this.pending.set(id, {
        resolve: (val) => {
          clearTimeout(timer);
          resolve(val);
        },
      });
      this._send({ jsonrpc: '2.0', id, method, params });
    });
  }

  _onData(chunk) {
    this.buf = Buffer.concat([this.buf, chunk]);
    while (true) {
      const sep = this.buf.indexOf('\r\n\r\n');
      if (sep === -1) break;
      const headers = this.buf.slice(0, sep).toString('ascii');
      const m = /Content-Length:\s*(\d+)/i.exec(headers);
      if (!m) {
        this.buf = this.buf.slice(sep + 4);
        continue;
      }
      const len = parseInt(m[1], 10);
      const total = sep + 4 + len;
      if (this.buf.length < total) break;
      const body = this.buf.slice(sep + 4, total).toString('utf8');
      this.buf = this.buf.slice(total);
      try {
        this._dispatch(JSON.parse(body));
      } catch (err) {
        this.output.appendLine(`[helo lsp] invalid JSON: ${err.message}`);
      }
    }
  }

  _dispatch(msg) {
    if (Object.prototype.hasOwnProperty.call(msg, 'id') && this.pending.has(msg.id)) {
      const entry = this.pending.get(msg.id);
      this.pending.delete(msg.id);
      entry.resolve(msg.result !== undefined ? msg.result : null);
      return;
    }
    if (msg.method === 'textDocument/publishDiagnostics' && msg.params) {
      this.onDiagnostics(msg.params);
    }
  }
}

function resolveHeloBin() {
  const cfg = vscode.workspace.getConfiguration('helonium').get('executablePath', 'helo');
  if (cfg && cfg !== 'helo') return cfg;
  const binName = process.platform === 'win32' ? 'helo.exe' : 'helo';
  const folders = vscode.workspace.workspaceFolders || [];
  for (const f of folders) {
    for (const rel of [`target/release/${binName}`, `target/debug/${binName}`]) {
      const cand = path.join(f.uri.fsPath, rel);
      if (fs.existsSync(cand)) return cand;
    }
  }
  const home = os.homedir();
  for (const cand of [
    path.join(home, '.helonium', 'bin', binName),
    path.join(home, '.cargo', 'bin', binName),
  ]) {
    if (fs.existsSync(cand)) return cand;
  }
  return cfg || 'helo';
}

function toVscodeRange(r) {
  return new vscode.Range(
    new vscode.Position(r.start.line, r.start.character),
    new vscode.Position(r.end.line, r.end.character),
  );
}

function runHeloInTerminal(args) {
  const bin = resolveHeloBin();
  const term = vscode.window.activeTerminal || vscode.window.createTerminal('Helonium');
  term.show(true);
  term.sendText(`${bin} ${args}`);
}

function activate(context) {
  const output = vscode.window.createOutputChannel('Helonium');
  const diagCollection = vscode.languages.createDiagnosticCollection('helonium');
  context.subscriptions.push(output, diagCollection);

  const enableLsp = vscode.workspace.getConfiguration('helonium').get('enableLsp', true);
  let client = null;

  if (enableLsp) {
    client = new HeloLspClient(resolveHeloBin(), output, (params) => {
      try {
        const uri = vscode.Uri.parse(params.uri);
        const list = (params.diagnostics || []).map((d) => {
          const diag = new vscode.Diagnostic(
            toVscodeRange(d.range),
            d.code ? `[${d.code}] ${d.message}` : d.message,
            vscode.DiagnosticSeverity.Error,
          );
          diag.source = d.source || 'helonium';
          diag.code = d.code;
          return diag;
        });
        diagCollection.set(uri, list);
      } catch (err) {
        output.appendLine(`[helo lsp] diagnostics map error: ${err.message}`);
      }
    });

    if (client.start()) {
      for (const doc of vscode.workspace.textDocuments) {
        if (doc.languageId === 'helonium') {
          client.notify('textDocument/didOpen', {
            textDocument: { uri: doc.uri.toString(), languageId: 'helonium', version: doc.version, text: doc.getText() },
          });
        }
      }
      context.subscriptions.push(
        vscode.workspace.onDidOpenTextDocument((doc) => {
          if (doc.languageId === 'helonium') {
            client.notify('textDocument/didOpen', {
              textDocument: { uri: doc.uri.toString(), languageId: 'helonium', version: doc.version, text: doc.getText() },
            });
          }
        }),
        vscode.workspace.onDidChangeTextDocument((ev) => {
          if (ev.document.languageId === 'helonium') {
            client.notify('textDocument/didChange', {
              textDocument: { uri: ev.document.uri.toString(), version: ev.document.version },
              contentChanges: [{ text: ev.document.getText() }],
            });
          }
        }),
        vscode.workspace.onDidSaveTextDocument((doc) => {
          if (doc.languageId === 'helonium') {
            client.notify('textDocument/didSave', { textDocument: { uri: doc.uri.toString() } });
          }
        }),
        vscode.languages.registerHoverProvider('helonium', {
          async provideHover(doc, pos) {
            const res = await client.request('textDocument/hover', {
              textDocument: { uri: doc.uri.toString() },
              position: { line: pos.line, character: pos.character },
            });
            if (!res || !res.contents) return null;
            const md = typeof res.contents === 'string' ? res.contents : (res.contents.value || '');
            return new vscode.Hover(new vscode.MarkdownString(md));
          },
        }),
        vscode.languages.registerDefinitionProvider('helonium', {
          async provideDefinition(doc, pos) {
            const res = await client.request('textDocument/definition', {
              textDocument: { uri: doc.uri.toString() },
              position: { line: pos.line, character: pos.character },
            });
            if (!res || !res.uri || !res.range) return null;
            return new vscode.Location(vscode.Uri.parse(res.uri), toVscodeRange(res.range));
          },
        }),
        vscode.languages.registerCompletionItemProvider('helonium', {
          async provideCompletionItems(doc, pos) {
            const res = await client.request('textDocument/completion', {
              textDocument: { uri: doc.uri.toString() },
              position: { line: pos.line, character: pos.character },
            });
            const items = (res && res.items) ? res.items : [];
            return items.map((it) => new vscode.CompletionItem(it.label, vscode.CompletionItemKind.Keyword));
          },
        }, '.', ':'),
        vscode.languages.registerDocumentFormattingEditProvider('helonium', {
          async provideDocumentFormattingEdits(doc, options) {
            const edits = await client.request('textDocument/formatting', {
              textDocument: { uri: doc.uri.toString() },
              options,
            });
            if (!Array.isArray(edits)) return [];
            return edits.map((e) => vscode.TextEdit.replace(toVscodeRange(e.range), e.newText));
          },
        }),
        { dispose: () => client && client.stop() },
      );
    }
  }

  context.subscriptions.push(
    vscode.commands.registerCommand('helonium.oracleAudit', () => {
      const target = vscode.window.activeTextEditor ? `"${vscode.window.activeTextEditor.document.fileName}"` : '.';
      runHeloInTerminal(`oracle ${target}`);
    }),
    vscode.commands.registerCommand('helonium.runTests', () => {
      runHeloInTerminal('test --all');
    }),
    vscode.commands.registerCommand('helonium.formatDocument', async () => {
      await vscode.commands.executeCommand('editor.action.formatDocument');
    }),
  );
}

function deactivate() {}

module.exports = { activate, deactivate };
