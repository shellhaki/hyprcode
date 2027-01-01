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

// The hares' eyes follow the pointer, or a finger.
const hares = document.querySelectorAll(".hare");

function follow(event) {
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

const result = document.getElementById("result");

// Shows the way to install that fits this computer. Phones get a hint, because
// HyprCode runs on a computer.
const system = navigator.userAgentData?.platform || navigator.userAgent;
let platform = "mac";
const other = document.getElementById("other");
if (/android|iphone|ipad/i.test(navigator.userAgent) || (/mac/i.test(system) && navigator.maxTouchPoints > 1)) {
  result.textContent = "Paste it in a terminal on your Mac. HyprCode runs on a computer.";
} else if (/win/i.test(system)) {
  platform = "windows";
  document.getElementById("field").hidden = true;
  document.getElementById("download").hidden = false;
  result.textContent = "Unpack it, then open HyprCode.exe. If Windows warns you: More info, Run anyway.";
  other.textContent = "Mac and Linux";
} else if (/linux|x11/i.test(system)) {
  platform = "linux";
  result.textContent = "Linux beta. Paste it in a terminal on 64-bit Linux.";
  other.textContent = "Mac and Windows";
}

// Keep the stacked instructions and their headings until the tabs are ready.
const systems = document.querySelector(".systems");
const tabs = [...systems.querySelectorAll('[role="tab"]')];

function selectPlatform(id) {
  for (const tab of tabs) {
    const panel = document.getElementById(tab.getAttribute("aria-controls"));
    const selected = panel.id === id;
    tab.setAttribute("aria-selected", String(selected));
    tab.tabIndex = selected ? 0 : -1;
    panel.hidden = !selected;
  }
}

tabs.forEach((tab, index) => {
  const id = tab.getAttribute("aria-controls");
  const panel = document.getElementById(id);
  panel.setAttribute("role", "tabpanel");
  panel.setAttribute("aria-labelledby", tab.id);
  tab.addEventListener("click", () => selectPlatform(id));
  tab.addEventListener("keydown", (event) => {
    let next;
    switch (event.key) {
      case "ArrowLeft": next = (index + tabs.length - 1) % tabs.length; break;
      case "ArrowRight": next = (index + 1) % tabs.length; break;
      case "Home": next = 0; break;
      case "End": next = tabs.length - 1; break;
      default: return;
    }
    event.preventDefault();
    tabs[next].focus();
    tabs[next].click();
  });
});
selectPlatform(platform);
systems.hidden = false;

// Only the code is copied, including when clipboard access is blocked.
const control = document.getElementById("copy-control");
for (const field of document.querySelectorAll(".field")) {
  field.append(control.content.cloneNode(true));
  const command = field.querySelector("code");
  const button = field.querySelector("button");
  const status = field.querySelector('[role="status"]');
  let reset;
  button.addEventListener("click", async () => {
    clearTimeout(reset);
    button.classList.remove("copied");
    status.textContent = "";
    try {
      await navigator.clipboard.writeText(command.textContent);
      button.classList.add("copied");
      status.textContent = "Copied";
    } catch {
      getSelection().selectAllChildren(command);
      status.textContent = "Command selected. Press Command+C or Ctrl+C to copy it.";
    }
    reset = setTimeout(() => {
      button.classList.remove("copied");
      status.textContent = "";
    }, 2000);
  });
}

// The star count, from GitHub. Without an answer only the GitHub mark shows.
fetch("https://api.github.com/repos/shellhaki/hyprcode")
  .then((answer) => (answer.ok ? answer.json() : null))
  .then((repo) => {
    if (!Number.isInteger(repo?.stargazers_count)) return;
    const count = repo.stargazers_count;
    const stars = document.getElementById("stars");
    stars.lastElementChild.textContent = count < 1000 ? count : `${(count / 1000).toFixed(1)}k`;
    stars.hidden = false;
    document.getElementById("github").setAttribute("aria-label", `HyprCode on GitHub, ${count} ${count === 1 ? "star" : "stars"}`);
  })
  .catch(() => {});

// The features tick off as you scroll, like an agent's own steps. The next one spins.
const steps = document.querySelector(".steps");
const rows = [...steps.querySelectorAll("li")];

function tick() {
  const line = innerHeight * 0.62;
  const atEnd = innerHeight + scrollY >= document.body.scrollHeight - 4;
  let now = false;
  for (const row of rows) {
    const done = atEnd || row.getBoundingClientRect().top < line;
    row.classList.toggle("done", done);
    row.classList.toggle("now", !done && !now);
    now ||= !done;
  }
}

if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
  steps.classList.add("live");
  addEventListener("scroll", tick, { passive: true });
  addEventListener("resize", tick);
  tick();
}

// The hero video plays only while it is on screen, and never by itself for
// people who asked for less motion.
const hero = document.getElementById("hero");
const heroButton = document.getElementById("hero-play");
let wanted = !matchMedia("(prefers-reduced-motion: reduce)").matches;
let visible = false;

function heroChanged() {
  if (wanted && visible) hero.play().catch(() => {});
  else hero.pause();
  hero.parentElement.classList.toggle("paused", !wanted);
  heroButton.setAttribute("aria-label", wanted ? "Pause the video" : "Play the video");
}
heroButton.addEventListener("click", () => {
  wanted = !wanted;
  heroChanged();
});
new IntersectionObserver(([entry]) => {
  visible = entry.isIntersecting;
  heroChanged();
}, { threshold: 0.25 }).observe(hero);
heroChanged();
