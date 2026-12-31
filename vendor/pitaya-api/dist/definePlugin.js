/**
 * What a plugin can ask for in its manifest. Contributions need nothing, except what reads the text
 * of notes: `inline` and `semantic` rules and fold providers need `vault:read`. `plugins:read`
 * gives the ids of the other plugins that are on, and `workers` lets the plugin start a `Worker`.
 *
 * @category Definition
 */
export const PLUGIN_PERMISSIONS = [
    "vault:read",
    "vault:write",
    "vault:delete",
    "vault:watch",
    "editor:read",
    "editor:write",
    "workspace:tabs",
    "theme:read",
    "bookmarks:read",
    "bookmarks:write",
    "data",
    "notifications",
    "plugins:read",
    "workers",
];
/**
 * Declare a plugin. Hosts register the manifest and contributions without running plugin code;
 * handlers run on first use, and everything is disposed together when the plugin is disabled.
 *
 * @category Definition
 */
export function definePlugin(definition) {
    return definition;
}
