-- Veyll Trace DAP setup for nvim-dap
local dap = require("dap")

dap.adapters["veyl-trace"] = {
  type = "executable",
  command = "veyl-trace-dap",
  args = { "--stdio" },
}

dap.configurations.veyll = {
  {
    type = "veyl-trace",
    request = "launch",
    name = "Launch .vyl / .vyltrace",
    program = "${file}",
  },
  {
    type = "veyl-trace",
    request = "attach",
    name = "Attach to .vyltrace",
    traceFile = "${file}",
  },
}

-- Recommended reversible-debugging keymaps:
-- vim.keymap.set("n", "<F9>", dap.step_back)
-- vim.keymap.set("n", "<S-F5>", dap.reverse_continue)
