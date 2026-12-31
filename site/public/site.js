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

// Copies the install command. If the browser refuses, it selects the text instead.
const command = document.getElementById("command");
const copy = document.getElementById("copy");
const result = document.getElementById("result");
const WHERE = result.textContent;
let back;

copy.hidden = false;
copy.addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText(command.textContent);
    copy.textContent = "Copied";
    result.textContent = "Copied. Paste it in a terminal and press Enter.";
  } catch {
    getSelection().selectAllChildren(command);
    result.textContent = "Press Command+C or Ctrl+C to copy it.";
  }
  clearTimeout(back);
  back = setTimeout(() => {
    copy.textContent = "Copy";
    result.textContent = WHERE;
  }, 5000);
});
