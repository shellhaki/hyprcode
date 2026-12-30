const root = document.documentElement;

// Light and dark. The page follows the system until the toggle is used.
// Choosing what the system already uses goes back to following it.
const systemDark = matchMedia("(prefers-color-scheme: dark)");
const modeButton = document.getElementById("mode");

function isDark() {
  return root.dataset.mode ? root.dataset.mode === "dark" : systemDark.matches;
}

function modeChanged() {
  const dark = isDark();
  modeButton.setAttribute("aria-label", dark ? "Use light mode" : "Use dark mode");
  for (const meta of document.querySelectorAll('meta[name="theme-color"]')) {
    meta.content = dark ? "#000000" : "#ffffff";
  }
}

modeButton.addEventListener("click", () => {
  const dark = !isDark();
  if (dark === systemDark.matches) delete root.dataset.mode;
  else root.dataset.mode = dark ? "dark" : "light";
  try {
    if (root.dataset.mode) localStorage.setItem("mode", root.dataset.mode);
    else localStorage.removeItem("mode");
  } catch {
    // Storage can be blocked. The choice then lasts until the page closes.
  }
  modeChanged();
});
systemDark.addEventListener("change", modeChanged);
modeButton.hidden = false;
modeChanged();

// Four copies of the logos, so the row stays full while it slides by one copy.
const marquee = document.querySelector(".marquee");
const logos = marquee.querySelector("ul");
const track = document.createElement("div");
track.className = "moving";
marquee.append(track);
track.append(logos);
for (let copy = 0; copy < 3; copy++) {
  const extra = logos.cloneNode(true);
  extra.setAttribute("aria-hidden", "true");
  track.append(extra);
}

// The light and the hares' eyes follow the pointer, or a finger.
const backdrop = document.querySelector(".backdrop");
const hares = document.querySelectorAll(".hare");

function follow(event) {
  backdrop.classList.add("follow");
  backdrop.style.setProperty("--x", `${(event.clientX / innerWidth) * 100}%`);
  backdrop.style.setProperty("--y", `${(event.clientY / innerHeight) * 100}%`);

  for (const hare of hares) {
    const box = hare.getBoundingClientRect();
    const x = event.clientX - (box.left + box.width / 2);
    const y = event.clientY - (box.top + box.width * 0.78);
    const far = Math.hypot(x, y) || 1;
    const reach = 9 * Math.min(1, far / 120);
    const eyes = hare.querySelector(".eyes");
    eyes.style.animation = "none";
    eyes.style.transform = `translate(${(x / far) * reach}px, ${(y / far) * reach}px)`;
  }
}

if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
  addEventListener("pointermove", follow, { passive: true });
  addEventListener("pointerdown", follow, { passive: true });
}

const form = document.querySelector("form");
const email = form.elements.email;
const send = form.querySelector("button");
const result = document.getElementById("result");
const PROMISE = result.textContent;
const WRONG_ADDRESS = "That email address doesn’t look right. Check it and try again.";

form.noValidate = true;

function say(text, bad = false) {
  result.textContent = text;
  result.classList.toggle("bad", bad);
}

function rejectAddress() {
  email.setAttribute("aria-invalid", "true");
  say(WRONG_ADDRESS, true);
  email.focus();
}

email.addEventListener("input", () => {
  email.removeAttribute("aria-invalid");
  say(PROMISE);
});

// The button slides to the middle, shrinks to a circle and draws a tick.
function showJoined() {
  const field = form.querySelector(".field");
  const tick = form.querySelector(".tick");
  const start = send.getBoundingClientRect();
  field.classList.add("joined");
  email.blur();
  say("You’re on the list. We’ll email you when HyprCode is out.");
  result.tabIndex = -1;
  result.focus({ preventScroll: true });
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;

  const end = tick.getBoundingClientRect();
  const x = start.left + start.width / 2 - (end.left + end.width / 2);
  const y = start.top + start.height / 2 - (end.top + end.height / 2);
  tick.animate([
    { width: `${start.width}px`, height: `${start.height}px`, transform: `translate(calc(-50% + ${x}px), calc(-50% + ${y}px))` },
    { width: `${end.width}px`, height: `${end.height}px`, transform: "translate(-50%, -50%)" },
  ], { duration: 520, easing: "cubic-bezier(.3, 1.25, .5, 1)" });
  // The hares look at the tick.
  follow({ clientX: end.left + end.width / 2, clientY: end.top + end.height / 2 });
}

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  if (send.disabled) return;
  if (!email.checkValidity()) return rejectAddress();
  send.disabled = true;
  say("Saving…");
  try {
    const reply = await fetch(form.action, {
      method: "POST",
      headers: { "content-type": "application/json", accept: "application/json" },
      body: JSON.stringify({ email: email.value.trim() }),
      signal: AbortSignal.timeout(15000),
    });
    if (reply.status === 400) return rejectAddress();
    if (reply.status === 429) return say("Too many tries. Wait a minute, then try again.", true);
    if (!reply.ok) throw new Error(`Status ${reply.status}`);
    return showJoined();
  } catch {
    say("We couldn’t save that. Check your connection and try again.", true);
  } finally {
    send.disabled = false;
  }
});
