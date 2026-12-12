-- Helonium v2.0 (.hl) support for Neovim (>= 0.10): Filetype, Tree-sitter, and `helo lsp`.
-- Source this file from your init.lua or place in runtimepath/plugin/helonium.lua.

vim.filetype.add({
  extension = {
    hl = "helonium",
  },
})

-- Register Tree-sitter parser (points to editors/tree-sitter in repo root when configured)
local ok_parsers, parsers = pcall(require, "nvim-treesitter.parsers")
if ok_parsers then
  local cfg = parsers.get_parser_configs()
  cfg.helonium = {
    install_info = {
      url = "https://github.com/Codernic-dev/helonium.dev",
      location = "editors/tree-sitter",
      files = { "src/parser.c" },
      requires_generate_from_grammar = false,
    },
    filetype = "helonium",
  }
end

-- Auto-start native `helo lsp` on `.hl` buffers
vim.api.nvim_create_autocmd("FileType", {
  pattern = "helonium",
  callback = function(ev)
    local root = vim.fs.root(ev.buf, { "codernic-manifest.json", "codernic-app.json", "helo.toml", ".git" })
    local cmd = { "helo", "lsp" }
    if root then
      for _, rel in ipairs({ "/target/release/helo", "/target/debug/helo" }) do
        if vim.fn.executable(root .. rel) == 1 then
          cmd = { root .. rel, "lsp" }
          break
        end
      end
    end
    if vim.fn.executable(cmd[1]) == 1 then
      vim.lsp.start({
        name = "helo-lsp",
        cmd = cmd,
        root_dir = root or vim.fn.getcwd(),
      })
    end
  end,
})
