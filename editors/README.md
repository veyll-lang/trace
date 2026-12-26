# Editor DAP Presets

`veyl-trace-dap` (or `veyl-trace dap --stdio`) implements the Debug Adapter Protocol with `supportsStepBack: true`, `reverseContinue`, data breakpoints on state variables, logpoints, hit-count conditions, temporal watch evaluation (`X(t - 1)`, `delta(Path)`), and `.vyl` source-span mapping.

- **VS Code (`veyll-lang/vscode`):** Copy [`vscode/launch.json`](vscode/launch.json) into `.vscode/launch.json`.
- **Neovim (`nvim-dap`):** Source [`neovim/nvim-dap.lua`](neovim/nvim-dap.lua) in your Neovim config.
- **Prism (`veyll-lang/prism`):** Uses [`prism/trace-dap.json`](prism/trace-dap.json) capability manifest.
