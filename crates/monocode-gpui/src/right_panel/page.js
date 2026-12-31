// Reads and acts on the page for the agent. It runs beside the page's own
// code in a separate world, so the page cannot change it or see the numbers.
// It gets data only: the agent never sends code.
(({ action, control, text, enter, to, local }) => {
  const LIMIT = 16000;
  const CONTROLS = 'a[href],button,input,select,textarea,summary,[contenteditable=""],[contenteditable="true"],' +
    ["button", "link", "tab", "checkbox", "radio", "switch", "menuitem", "option", "combobox", "textbox"]
      .map((role) => `[role="${role}"]`).join(",");
  const SKIP = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEMPLATE", "HEAD", "SVG", "CANVAS", "VIDEO", "AUDIO"]);
  const clean = (value, max = 160) => String(value ?? "").replace(/\s+/g, " ").trim().slice(0, max);
  const secret = (e) => e.tagName === "INPUT" && (e.type === "password" || /password|one-time-code|cc-/.test(e.autocomplete));
  const visible = (e) => e.checkVisibility
    ? e.checkVisibility({ opacityProperty: true, visibilityProperty: true })
    : e.getClientRects().length > 0;
  const kind = (e) => {
    const role = e.getAttribute("role");
    if (role) return role;
    if (e.tagName === "A") return "link";
    if (e.tagName === "INPUT") {
      return ["button", "submit", "reset", "image"].includes(e.type) ? "button"
        : ["checkbox", "radio"].includes(e.type) ? e.type : `${e.type} field`;
    }
    return { BUTTON: "button", SUMMARY: "button", SELECT: "list", TEXTAREA: "text field" }[e.tagName] || "text field";
  };
  // A label can hold its field, and the choices of a list are not its name.
  const words = (l) => {
    const copy = l.cloneNode(true);
    copy.querySelectorAll("select,textarea,button").forEach((field) => field.remove());
    return copy.textContent;
  };
  const label = (e) => {
    const by = (e.getAttribute("aria-labelledby") || "").split(/\s+/).filter(Boolean)
      .map((id) => e.getRootNode().getElementById?.(id)?.textContent).join(" ");
    const field = ["INPUT", "SELECT", "TEXTAREA"].includes(e.tagName);
    return clean(by) || clean(e.getAttribute("aria-label")) ||
      clean(field ? [...(e.labels || [])].map(words).join(" ") : e.innerText) ||
      (e.type === "submit" || e.type === "button" ? clean(e.value) : "") ||
      clean(e.placeholder) || clean(e.title) || clean(e.querySelector?.("img")?.alt) || clean(e.name) || "no name";
  };
  const state = (e) => {
    const parts = [];
    if (e.disabled || e.getAttribute("aria-disabled") === "true") parts.push("disabled");
    if (e.checked || e.getAttribute("aria-checked") === "true") parts.push("on");
    if (e.getAttribute("aria-expanded")) parts.push(e.getAttribute("aria-expanded") === "true" ? "open" : "closed");
    if (e.getAttribute("aria-selected") === "true") parts.push("selected");
    if (secret(e)) {
      if (e.value) parts.push("filled in");
    } else if (e.tagName === "SELECT") {
      parts.push(`"${clean(e.selectedOptions[0]?.label)}" of: ${clean([...e.options].map((o) => o.label).join(", "), 300)}`);
    } else if (["INPUT", "TEXTAREA"].includes(e.tagName) && e.value && !/^(button|submit|reset|checkbox|radio)$/.test(e.type)) {
      parts.push(`contains "${clean(e.value)}"`);
    }
    return parts.length ? ` (${parts.join("; ")})` : "";
  };

  const read = () => {
    const found = [];
    let out = "";
    const line = () => { if (out && !out.endsWith("\n")) out += "\n"; };
    const walk = (node) => {
      if (out.length > LIMIT) return;
      if (node.nodeType === Node.TEXT_NODE) {
        const words = node.data.replace(/\s+/g, " ");
        if (words.trim()) out += out.endsWith("\n") ? words.trimStart() : words;
        return;
      }
      if (node.nodeType !== Node.ELEMENT_NODE || SKIP.has(node.tagName.toUpperCase())) return;
      const display = getComputedStyle(node).display;
      if (display === "none" || (display !== "contents" && !visible(node))) return;
      if (node.matches(CONTROLS)) {
        const name = label(node);
        found.push({ element: node, name });
        out += `${out && !/\s$/.test(out) ? " " : ""}[${found.length}] ${kind(node)} "${name}"${state(node)} `;
        return;
      }
      if (node.tagName === "IMG") {
        if (clean(node.alt)) out += ` (picture: ${clean(node.alt)}) `;
        return;
      }
      if (node.tagName === "IFRAME") {
        line();
        out += "(another page is shown here and cannot be read)\n";
        return;
      }
      const block = !display.startsWith("inline") && display !== "contents";
      if (block) line();
      if (/^H[1-6]$/.test(node.tagName)) out += "#".repeat(+node.tagName[1]) + " ";
      if (node.tagName === "LI") out += "- ";
      const children = node.tagName === "SLOT" && node.assignedNodes().length
        ? node.assignedNodes() : (node.shadowRoot || node).childNodes;
      for (const child of children) walk(child);
      if (block) line();
    };
    if (document.body) walk(document.body);
    globalThis.hyprcodeControls = found;
    const long = out.length > LIMIT;
    return { text: out.slice(0, LIMIT).trim() + (long ? "\n(The page is longer. This is the first part.)" : "") };
  };

  const pick = () => {
    const known = globalThis.hyprcodeControls?.[control - 1];
    if (!known?.element.isConnected || !visible(known.element) || label(known.element) !== known.name) {
      return { error: "That control changed or is gone. Read the page again." };
    }
    const e = known.element;
    if (e.disabled || e.getAttribute("aria-disabled") === "true") return { error: `"${known.name}" is disabled.` };
    e.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
    return { e, name: known.name };
  };

  const click = () => {
    const { e, name, error } = pick();
    if (error) return { error };
    if (!local && !e.closest("a[href]")) {
      return { error: "On other sites you can only follow links. Ask the user to do this step." };
    }
    const box = e.getBoundingClientRect();
    const at = { bubbles: true, cancelable: true, composed: true, view: window, button: 0,
      clientX: box.x + box.width / 2, clientY: box.y + box.height / 2 };
    e.dispatchEvent(new PointerEvent("pointerdown", { ...at, buttons: 1, isPrimary: true, pointerType: "mouse" }));
    e.dispatchEvent(new MouseEvent("mousedown", { ...at, buttons: 1 }));
    e.focus?.({ preventScroll: true });
    e.dispatchEvent(new PointerEvent("pointerup", { ...at, isPrimary: true, pointerType: "mouse" }));
    e.dispatchEvent(new MouseEvent("mouseup", at));
    e.click();
    return { done: `Clicked "${name}"` };
  };

  const type = () => {
    if (!local) return { error: "Typing works only on this computer's pages. Ask the user to do this step." };
    const { e, name, error } = pick();
    if (error) return { error };
    e.focus();
    if (e.tagName === "SELECT") {
      const option = [...e.options].find((o) => clean(o.label) === clean(text) || o.value === text);
      if (!option) return { error: `"${name}" has no such choice.` };
      e.value = option.value;
    } else if (["INPUT", "TEXTAREA"].includes(e.tagName)) {
      if (/^(file|checkbox|radio|button|submit|reset|image)$/.test(e.type)) return { error: `"${name}" does not take text.` };
      // The page's framework watches the plain setter, so use the built-in one.
      const owner = e.tagName === "INPUT" ? HTMLInputElement : HTMLTextAreaElement;
      Object.getOwnPropertyDescriptor(owner.prototype, "value").set.call(e, text);
    } else if (e.isContentEditable) {
      getSelection().selectAllChildren(e);
      document.execCommand("insertText", false, text);
    } else {
      return { error: `"${name}" does not take text.` };
    }
    if (!e.isContentEditable) {
      e.dispatchEvent(new InputEvent("input", { bubbles: true, composed: true, data: text, inputType: "insertText" }));
      e.dispatchEvent(new Event("change", { bubbles: true }));
    }
    if (enter) {
      const key = { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true, cancelable: true, composed: true };
      const go = e.dispatchEvent(new KeyboardEvent("keydown", key));
      e.dispatchEvent(new KeyboardEvent("keyup", key));
      if (go && e.tagName === "INPUT") e.form?.requestSubmit();
    }
    return { done: `Typed in "${name}"` };
  };

  const scroll = () => {
    const root = document.scrollingElement;
    // Many apps scroll a panel and not the page itself.
    const target = root.scrollHeight > root.clientHeight + 1 ? root
      : [...document.querySelectorAll("body *")]
        .filter((e) => e.scrollHeight > e.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(e).overflowY))
        .sort((a, b) => b.clientHeight * b.clientWidth - a.clientHeight * a.clientWidth)[0] || root;
    const end = target.scrollHeight - target.clientHeight;
    const step = target.clientHeight * 0.8;
    const top = { top: 0, bottom: end, up: target.scrollTop - step, down: target.scrollTop + step }[to];
    target.scrollTo({ top, behavior: "instant" });
    return { done: end > 0 ? `Scrolled to ${Math.round(target.scrollTop / end * 100)}% of the page` : "The whole page is already visible" };
  };

  let result;
  try {
    result = { read, click, type, scroll }[action]();
  } catch (error) {
    result = { error: `The page did not allow this: ${clean(error?.message)}` };
  }
  return JSON.stringify(result);
})
