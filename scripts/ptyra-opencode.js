// Save as .opencode/plugins/ptyra.js with ptyra on PATH.
export const Ptyra = async ({ $ }) => ({
  event: async ({ event }) => {
    if (!process.env.PTYRA_REPORT) return;
    const state = event.type === "permission.asked" ? "blocked"
      : event.type === "session.idle" ? "done"
      : event.type === "session.status" && event.properties.status.type === "busy" ? "working"
      : null;
    if (state) await $`ptyra report opencode ${state}`.quiet().nothrow();
  },
});
