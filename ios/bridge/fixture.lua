-- Private server fixture. Echo the arguments to a disposable terminal.
rex.action {
  name = "project_agent",
  title = "Project fixture",
  args = { op = "string", project = "string?", agent = "string?", task = "string?", effort = "string?", phone = "boolean?" },
  run = function(ctx, args)
    if ctx.server or ctx.session_id then error("Unexpected target") end
    if args.op == "list" then
      return {
        projects = { "demo/Atlas", "demo/Studio", "demo/Inbox", "demo/Website", "tools/Studio" },
        agents = { "codex", "claude", "agy" }, without_project = true, codex_effort = true, phone = true
      }
    end
    local project = args.project or "No project"
    if not args.phone then error("It comes from the phone") end
    if args.op ~= (args.project and "start" or "start_without_project") then error("Unexpected operation") end
    local command = { "/bin/sh", "-c", [[printf '%s\n' "$@"; read -r reply]], "stub",
                      project, args.agent, args.effort or "default", args.task }
    local layout = rex.layout.block { flavor = "com.superlogical.terminal.shell", options = { command = command } }
    local result = assert(rex.call("session.create", {
      label = project, initial_windows = { { window_label = "Project fixture", layout = layout } }
    }))
    if args.task == "Lose reply" then error("Private server diagnostics") end
    return { session_id = result.session_id, window_id = result.initial_windows[1].window_id }
  end,
}
