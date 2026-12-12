// discord.muzic.stream -> the community Discord. A 302 on purpose: the invite can change without caches holding on to the old one.
const INVITE = "https://discord.gg/6Hj4xaSjp3";

export default {
  fetch: () => Response.redirect(INVITE, 302),
};
