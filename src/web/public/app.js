import { renderMarkdown } from "/markdown.js";

const $ = (id) => document.getElementById(id);
const transcript = $("transcript");
const empty = $("empty");
const composerEl = document.querySelector(".composer");
const settingsButton = $("settings-button");
const settingsModal = $("settings-modal");
const settingsClose = $("settings-close");
const settingsModel = $("settings-model");
const settingsPermission = $("settings-permission");
const settingsPermissionHint = $("settings-permission-hint");
const settingsError = $("settings-error");
const settingsSession = $("settings-session");
const settingsState = $("settings-state");
const input = $("input");
const sendButton = $("send");
const stopButton = $("stop");
const statusEl = $("status");
const metaEl = $("meta");
const tokenModal = $("token-modal");
const tokenForm = $("token-form");
const tokenInput = $("token-input");
const permissionModal = $("permission-modal");
const permissionTool = $("permission-tool");
const permissionReason = $("permission-reason");
const permissionPreview = $("permission-preview");
const permissionDiff = $("permission-diff");
const contextBar = $("context-bar");
const contextLabel = $("context-label");
const questionModal = $("question-modal");
const questionForm = $("question-form");
const questionBody = $("question-body");
const trustBar = $("trust-bar");
const trustLabel = $("trust-label");
const trustModal = $("trust-modal");
const trustItems = $("trust-items");
const artifactModal = $("artifact-modal");
const artifactList = $("artifact-list");
const artifactFrame = $("artifact-frame");
const artifactPlaceholder = $("artifact-placeholder");
const artifactsDelete = $("artifacts-delete");
const artifactCreateModal = $("artifact-create-modal");
const artifactCreateForm = $("artifact-create-form");
const artifactCreateName = $("artifact-create-name");
const artifactCreateHtml = $("artifact-create-html");
const artifactCreateError = $("artifact-create-error");
const sessionModal = $("session-modal");
const sessionList = $("session-list");
const sessionsButton = $("sessions-button");
const newSessionButton = $("new-session");
const sessionFormModal = $("session-form-modal");
const sessionForm = $("session-form");
const sessionFormTitle = $("session-form-title");
const sessionFormInput = $("session-form-input");
const sessionFormSubmit = $("session-form-submit");

let socket = null;
let token = "";
let busy = false;
let intentionalClose = false;
let reconnectTimer = null;
let failures = 0;
let currentSessionId = "";
let currentProvider = "";
let currentModel = "";
let providerStatuses = [];
let currentPermissionMode = "";
let sessions = [];
let pendingSessionAction = null;
let currentQuestion = null;
let trustState = null;
let artifacts = [];
let activeArtifactId = null;
let deleteArmed = false;
let deleteTimer = null;
let artifactsOpening = false;
let exampleChecked = false;
let currentAssistant = null;
let renderTimer = null;
const tools = new Map();

function setStatus(text, state) {
  statusEl.textContent = text;
  statusEl.dataset.state = state;
}

function scrollIfNearBottom() {
  const distance = transcript.scrollHeight - transcript.scrollTop - transcript.clientHeight;
  if (distance < 90) transcript.scrollTop = transcript.scrollHeight;
}

const SVG_NS = "http://www.w3.org/2000/svg";

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function toolIcon() {
  const wrapper = element("span", "icon");
  wrapper.setAttribute("aria-hidden", "true");
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("class", "icon-svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  const path = document.createElementNS(SVG_NS, "path");
  path.setAttribute("d", "M8 8l-4 4 4 4M16 8l4 4-4 4");
  svg.appendChild(path);
  wrapper.appendChild(svg);
  return wrapper;
}

function hideEmpty() {
  empty.hidden = true;
}

function addMessage(role, text, markdown = false) {
  hideEmpty();
  const wrap = element("div", `message ${role}`);
  wrap.appendChild(element("div", "who", role === "user" ? "you" : "KeyCode"));
  const body = element("div", markdown ? "body markdown" : "body");
  if (markdown) renderMarkdown(body, text);
  else body.textContent = text;
  wrap.appendChild(body);
  transcript.appendChild(wrap);
  scrollIfNearBottom();
  return body;
}

function textOf(content) {
  if (!Array.isArray(content)) return "";
  return content
    .filter((block) => block !== null && typeof block === "object" && block.type === "text")
    .map((block) => block.text ?? "")
    .join("");
}

function toolDetail(input) {
  if (input === null || typeof input !== "object") return "";
  for (const key of ["command", "file_path", "path", "pattern", "url", "description"]) {
    const value = input[key];
    if (typeof value === "string" && value.length > 0) {
      return value.length > 120 ? `${value.slice(0, 117)}…` : value;
    }
  }
  return "";
}

function addToolRow(event) {
  hideEmpty();
  const key = event.id ?? `${event.name}-${tools.size}`;
  const row = element("div", "tool");
  row.dataset.status = "pending";
  row.appendChild(toolIcon());
  row.appendChild(element("span", "name", event.name ?? "tool"));
  const detail = toolDetail(event.input);
  if (detail) row.appendChild(element("span", "detail", `· ${detail}`));
  row.appendChild(element("span", "outcome", "running"));
  const output = element("pre", "tool-output");
  output.hidden = true;
  row.addEventListener("click", () => {
    if (row.classList.contains("has-output")) output.hidden = !output.hidden;
  });
  transcript.append(row, output);
  tools.set(key, { row, output });
  scrollIfNearBottom();
}

function finishToolRow(event) {
  const entry = tools.get(event.id);
  if (!entry) return;
  entry.row.dataset.status = event.ok ? "ok" : "error";
  const outcome = entry.row.querySelector(".outcome");
  if (outcome) outcome.textContent = event.ok ? "ok" : "error";
  const text = typeof event.text === "string" ? event.text : "";
  if (text.length > 0) {
    entry.output.textContent = text.length > 4_000 ? `${text.slice(0, 4_000)}\n…` : text;
    entry.row.classList.add("has-output");
  }
}

function showError(message) {
  hideEmpty();
  transcript.appendChild(element("div", "error-banner", message));
  scrollIfNearBottom();
}

function renderMeta(info) {
  if (info === null || typeof info !== "object") return;
  const parts = [];
  if (info.provider) parts.push(info.provider);
  if (info.model) parts.push(info.model);
  if (info.sessionId) parts.push(info.sessionId.slice(0, 8));
  if (info.permissionMode) parts.push(info.permissionMode);
  metaEl.textContent = parts.join(" · ");
  currentSessionId = info.sessionId ?? currentSessionId;
  currentProvider = info.provider ?? currentProvider;
  currentModel = info.model ?? currentModel;
  currentPermissionMode = info.permissionMode ?? currentPermissionMode;
  if (settingsModal !== null && !settingsModal.hidden) renderSettings();
}

const permissionHints = {
  manual: "Ask before writes, shell commands, and network access.",
  acceptEdits: "Accept file edits; still ask for shell and network.",
  plan: "Read-only planning; edits and execution are blocked.",
  auto: "Approve safe actions automatically; ask for risky ones.",
  dontAsk: "Deny anything that would require approval.",
  bypassPermissions: "Skip permission prompts. Use only in a trusted workspace.",
};

function permissionHint(mode) {
  return permissionHints[mode] ?? permissionHints.manual;
}

function hideSettingsError() {
  settingsError.hidden = true;
  settingsError.textContent = "";
}

function showSettingsError(message) {
  settingsError.textContent = message;
  settingsError.hidden = false;
}

// Only providers that are ready to use. The KeyCode window manages the rest.
function renderModels() {
  settingsModel.textContent = "";
  for (const provider of providerStatuses) {
    const current = provider.id === currentProvider;
    if (!current && provider.local !== true && provider.configured !== true) continue;
    const group = document.createElement("optgroup");
    group.label = provider.name;
    const models = new Set([...(provider.models ?? []), provider.defaultModel, current ? currentModel : ""]);
    for (const model of models) {
      if (!model) continue;
      const option = element("option", "", model);
      option.value = JSON.stringify([provider.id, model]);
      option.selected = current && model === currentModel;
      group.appendChild(option);
    }
    settingsModel.appendChild(group);
  }
  settingsModel.disabled = busy || settingsModel.options.length === 0;
}

function renderSettings() {
  if (settingsModal === null) return;
  renderModels();
  const mode = currentPermissionMode.length > 0 ? currentPermissionMode : "manual";
  settingsPermission.value = mode;
  settingsPermissionHint.textContent = permissionHint(mode);
  settingsSession.textContent = currentSessionId.length > 0 ? currentSessionId.slice(0, 8) : "-";
  settingsState.textContent = statusEl.textContent || "-";
}

function openSettings() {
  settingsModal.hidden = false;
  send({ type: "providers" });
  hideSettingsError();
  renderSettings();
  settingsClose.focus();
}

function closeSettings() {
  settingsModal.hidden = true;
  hideSettingsError();
}

settingsButton.addEventListener("click", openSettings);
settingsClose.addEventListener("click", closeSettings);
settingsModal.addEventListener("click", (event) => {
  if (event.target === settingsModal) closeSettings();
});
settingsModel.addEventListener("change", () => {
  const [provider, model] = JSON.parse(settingsModel.value);
  hideSettingsError();
  setStatus("switching", "busy");
  send({ type: "model", provider, model });
});
settingsPermission.addEventListener("change", () => {
  const mode = settingsPermission.value;
  settingsPermissionHint.textContent = permissionHint(mode);
  if (socket === null || socket.readyState !== WebSocket.OPEN) {
    showSettingsError("Not connected to KeyCode.");
    renderSettings();
    return;
  }
  hideSettingsError();
  send({ type: "permission_mode", mode });
});

function renderContext(context) {
  if (!context || typeof context.file !== "string" || context.file.length === 0) {
    contextBar.hidden = true;
    contextLabel.textContent = "";
    return;
  }
  const base = context.file.split(/[\\/]/).pop() || context.file;
  const lines =
    typeof context.startLine === "number"
      ? `:${context.startLine}-${typeof context.endLine === "number" ? context.endLine : context.startLine}`
      : "";
  contextBar.hidden = false;
  contextLabel.textContent = `${base}${lines}`;
  contextBar.title =
    context.text && context.text.length > 0
      ? `${context.file}${lines} · ${context.text.length} selected characters`
      : `${context.file} · active file`;
}

function showPermission(permission) {
  if (permission === null) {
    permissionModal.hidden = true;
    return;
  }
  permissionTool.textContent = permission.tool;
  permissionReason.textContent = permission.reason;
  permissionModal.dataset.id = permission.id;
  permissionPreview.textContent = permission.preview ?? "";
  permissionPreview.hidden = !permission.preview;
  permissionDiff.textContent = permission.diff ?? "";
  permissionDiff.hidden = !permission.diff;
  permissionModal.hidden = false;
  const first = permissionModal.querySelector("button");
  if (first) first.focus();
}

function resolvePermission(choice) {
  if (permissionModal.hidden) return;
  const id = permissionModal.dataset.id;
  permissionModal.hidden = true;
  if (!id || socket === null || socket.readyState !== WebSocket.OPEN) return;
  socket.send(JSON.stringify({ type: "permission", id, choice }));
}

function showQuestion(question) {
  if (!question || !Array.isArray(question.questions) || question.questions.length === 0) {
    currentQuestion = null;
    questionModal.hidden = true;
    return;
  }
  currentQuestion = question;
  questionForm.dataset.id = question.id;
  questionBody.textContent = "";
  question.questions.forEach((item, index) => {
    const block = element("div", "question-item");
    block.appendChild(element("h3", "", item.header));
    block.appendChild(element("p", "", item.question));
    for (const option of item.options ?? []) {
      const label = element("label", "option");
      const input = element("input");
      input.type = item.multiple ? "checkbox" : "radio";
      input.name = `question-${index}`;
      input.value = option.label;
      label.appendChild(input);
      const text = element("span");
      text.appendChild(element("span", "option-label", option.label));
      if (option.description) {
        text.appendChild(element("span", "option-description", option.description));
      }
      label.appendChild(text);
      block.appendChild(label);
    }
    const custom = element("input", "question-custom");
    custom.type = "text";
    custom.placeholder = "Other answer…";
    block.appendChild(custom);
    questionBody.appendChild(block);
  });
  questionModal.hidden = false;
  const first = questionBody.querySelector("input");
  if (first) first.focus();
}

function submitQuestion(cancelled) {
  const id = questionForm.dataset.id;
  questionModal.hidden = true;
  currentQuestion = null;
  if (!id) return;
  if (cancelled) {
    send({ type: "answer", id, answers: [], cancelled: true });
    return;
  }
  const answers = [...questionBody.querySelectorAll(".question-item")].map((item, index) => {
    const header = item.querySelector("h3")?.textContent ?? "";
    const selected = [
      ...item.querySelectorAll(`input[name="question-${index}"]:checked`),
    ].map((input) => input.value);
    const custom = item.querySelector(".question-custom")?.value.trim() ?? "";
    return { header, selected, ...(custom.length > 0 ? { custom } : {}) };
  });
  send({ type: "answer", id, answers });
}

function applyTrust(trust) {
  trustState = trust;
  if (
    !trust ||
    trust.trusted === true ||
    !Array.isArray(trust.items) ||
    trust.items.length === 0
  ) {
    trustBar.hidden = true;
    trustModal.hidden = true;
    return;
  }
  const count = trust.items.length;
  trustLabel.textContent = trust.changed
    ? "Project configuration changed. Review before applying it."
    : `Project wants ${count} project-controlled setting${count === 1 ? "" : "s"}.`;
  trustBar.hidden = false;
}

function openTrustReview() {
  if (!trustState || !Array.isArray(trustState.items)) return;
  trustItems.textContent = "";
  for (const item of trustState.items) {
    const row = element("div", "trust-item");
    row.appendChild(element("span", "trust-kind", item.kind ?? "item"));
    row.appendChild(element("span", "trust-name", item.name ?? ""));
    row.appendChild(element("span", "trust-detail", item.detail ?? ""));
    trustItems.appendChild(row);
  }
  trustModal.hidden = false;
}

function sendTrust(accept) {
  trustModal.hidden = true;
  setStatus("switching", "busy");
  send({ type: "trust", accept });
}

function resetDeleteArm() {
  deleteArmed = false;
  if (deleteTimer !== null) clearTimeout(deleteTimer);
  deleteTimer = null;
  artifactsDelete.textContent = "Delete";
  artifactsDelete.classList.remove("danger");
}

function selectArtifact(id) {
  resetDeleteArm();
  activeArtifactId = id;
  renderArtifactList();
  artifactFrame.hidden = true;
  artifactFrame.src = "about:blank";
  artifactPlaceholder.hidden = false;
  artifactPlaceholder.textContent = "Loading preview…";
  send({ type: "artifact_preview", id });
}

function renderArtifactList() {
  artifactList.textContent = "";
  artifactsDelete.disabled = !artifacts.some((artifact) => artifact.id === activeArtifactId);
  if (artifacts.length === 0) {
    artifactList.appendChild(
      element("p", "hint", "No artifacts yet. Ask KeyCode to create one, or add one."),
    );
    return;
  }
  for (const artifact of artifacts) {
    const item = element("button", "artifact-item");
    item.type = "button";
    if (artifact.id === activeArtifactId) item.classList.add("active");
    item.appendChild(element("span", "name", artifact.name || artifact.id));
    item.appendChild(
      element(
        "span",
        "sub",
        `${artifact.id} · v${artifact.latestVersion} · ${new Date(artifact.createdAt).toLocaleString()}`,
      ),
    );
    item.addEventListener("click", () => selectArtifact(artifact.id));
    artifactList.appendChild(item);
  }
}

function showArtifactCreateError(message) {
  artifactCreateError.textContent = message;
  artifactCreateError.hidden = false;
}

function openArtifactCreate() {
  artifactCreateModal.hidden = false;
  artifactCreateError.hidden = true;
  artifactCreateName.value = "";
  artifactCreateHtml.value = "";
  artifactCreateName.focus();
}

function closeArtifactCreate() {
  artifactCreateModal.hidden = true;
  artifactCreateError.hidden = true;
}

function openArtifacts() {
  artifactModal.hidden = false;
  resetDeleteArm();
  artifactsOpening = true;
  renderArtifactList();
  send({ type: "artifacts" });
}

function showArtifactPreview(message) {
  if (message.id !== activeArtifactId) return;
  if (typeof message.url === "string" && message.url.length > 0) {
    artifactFrame.src = message.url;
    artifactFrame.hidden = false;
    artifactPlaceholder.hidden = true;
  } else {
    artifactFrame.hidden = true;
    artifactPlaceholder.hidden = false;
    artifactPlaceholder.textContent = "Preview unavailable.";
  }
}

function ensureAssistant() {
  if (currentAssistant === null) {
    currentAssistant = { body: addMessage("assistant", "", true), raw: "" };
  }
  return currentAssistant;
}

function scheduleRender() {
  if (renderTimer !== null) return;
  renderTimer = setTimeout(() => {
    renderTimer = null;
    if (currentAssistant) {
      renderMarkdown(currentAssistant.body, currentAssistant.raw);
      scrollIfNearBottom();
    }
  }, 60);
}

function flushAssistant() {
  if (renderTimer !== null) {
    clearTimeout(renderTimer);
    renderTimer = null;
  }
  if (currentAssistant) renderMarkdown(currentAssistant.body, currentAssistant.raw);
}

function applyBusy(value) {
  busy = value;
  sendButton.disabled = value;
  stopButton.disabled = !value;
  if (value) {
    setStatus("working", "busy");
  } else if (statusEl.dataset.state === "busy") {
    setStatus("ready", "ready");
  }
}

function startTurn() {
  applyBusy(true);
  currentAssistant = null;
}

function endTurn() {
  flushAssistant();
  applyBusy(false);
  currentAssistant = null;
  input.focus();
}

function resetTranscript() {
  if (renderTimer !== null) clearTimeout(renderTimer);
  renderTimer = null;
  currentAssistant = null;
  tools.clear();
  transcript.textContent = "";
  transcript.appendChild(empty);
  empty.hidden = false;
}

function renderHistory(messages) {
  resetTranscript();
  if (!Array.isArray(messages) || messages.length === 0) return;
  for (const message of messages) {
    if (message === null || typeof message !== "object" || !Array.isArray(message.content)) continue;
    if (message.role === "user") {
      const text = textOf(message.content);
      if (text.trim().length > 0) addMessage("user", text);
      for (const block of message.content) {
        if (block?.type === "tool_result") {
          finishToolRow({
            id: block.toolCallId,
            ok: block.ok === true,
            text: textOf(block.content),
          });
        }
      }
    } else if (message.role === "assistant") {
      const text = textOf(message.content);
      if (text.trim().length > 0) addMessage("assistant", text, true);
      for (const block of message.content) {
        if (block?.type === "tool_call") {
          addToolRow(block);
        }
      }
    }
  }
}

function handleEvent(event) {
  if (event === null || typeof event !== "object") return;
  switch (event.type) {
    case "text": {
      const assistant = ensureAssistant();
      assistant.raw += event.delta ?? "";
      scheduleRender();
      break;
    }
    case "thinking":
      break;
    case "tool_start":
      addToolRow(event);
      break;
    case "tool_result":
      finishToolRow(event);
      break;
    case "done":
      if (event.stopReason === "aborted") showError("Stopped.");
      break;
    case "error": {
      const error = event.error;
      const message =
        error !== null && typeof error === "object" && typeof error.userMessage === "string"
          ? error.userMessage
          : "The turn failed.";
      showError(message);
      break;
    }
    default:
      break;
  }
}

function send(message) {
  if (socket !== null && socket.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify(message));
  }
}

function renderSessionList() {
  sessionList.textContent = "";
  if (sessions.length === 0) {
    sessionList.appendChild(element("p", "", "No sessions in this directory yet."));
    return;
  }
  for (const session of sessions) {
    const row = element("div", "session-item");
    if (session.id === currentSessionId) row.classList.add("active");

    const open = element("button", "session-open");
    open.type = "button";
    open.appendChild(element("span", "name", session.name || session.id.slice(0, 8)));
    const when = new Date(session.createdAt).toLocaleString();
    open.appendChild(
      element(
        "span",
        "sub",
        `${session.provider}/${session.model} · ${session.messageCount} messages · ${when}`,
      ),
    );
    open.addEventListener("click", () => {
      sessionModal.hidden = true;
      setStatus("switching", "busy");
      send({ type: "resume", id: session.id });
    });

    const actions = element("div", "session-item-actions");
    const rename = element("button", "chip", "Rename");
    rename.type = "button";
    rename.addEventListener("click", () => openSessionForm("rename", session));
    const fork = element("button", "chip", "Fork");
    fork.type = "button";
    fork.addEventListener("click", () => openSessionForm("fork", session));
    actions.append(rename, fork);
    if (session.id !== currentSessionId) {
      const remove = element("button", "chip danger", "Delete");
      remove.type = "button";
      remove.addEventListener("click", () => {
        if (!window.confirm(`Delete session "${session.name}"? This cannot be undone.`)) return;
        send({ type: "delete", id: session.id });
      });
      actions.appendChild(remove);
    }

    row.append(open, actions);
    sessionList.appendChild(row);
  }
}

function openSessionForm(action, session) {
  pendingSessionAction = { action, id: session.id };
  sessionFormTitle.textContent = action === "fork" ? "Fork session" : "Rename session";
  sessionFormSubmit.textContent = action === "fork" ? "Fork" : "Save";
  sessionFormInput.value = action === "fork" ? `${session.name} fork` : session.name;
  sessionModal.hidden = true;
  sessionFormModal.hidden = false;
  sessionFormInput.focus();
  sessionFormInput.select();
}

function handleMessage(message) {
  switch (message.type) {
    case "hello":
      failures = 0;
      tokenModal.hidden = true;
      renderMeta(message.info);
      renderHistory(message.history ?? []);
      renderContext(message.context ?? null);
      showPermission(message.permission ?? null);
      showQuestion(message.question ?? null);
      applyTrust(message.trust ?? null);
      if (message.busy === true) startTurn();
      else setStatus("ready", "ready");
      break;
    case "event":
      handleEvent(message.event);
      break;
    case "permission":
      showPermission(message.permission ?? null);
      break;
    case "question":
      showQuestion(message.question ?? null);
      break;
    case "trust":
      applyTrust(message.trust ?? null);
      break;
    case "artifacts": {
      artifacts = Array.isArray(message.artifacts) ? message.artifacts : [];
      if (
        typeof message.select === "string" &&
        artifacts.some((artifact) => artifact.id === message.select)
      ) {
        closeArtifactCreate();
        selectArtifact(message.select);
        break;
      }
      if (message.example === true) {
        const newest = artifacts.reduce(
          (best, item) =>
            best === null || String(item.createdAt) > String(best.createdAt) ? item : best,
          null,
        );
        if (newest !== null) {
          selectArtifact(newest.id);
          break;
        }
      }
      if (artifactsOpening) {
        artifactsOpening = false;
        const example = artifacts.find((artifact) => artifact.name === "Example artifact");
        if (example !== undefined) {
          selectArtifact(example.id);
          break;
        }
        if (!exampleChecked) {
          exampleChecked = true;
          send({ type: "artifact_example" });
          break;
        }
        if (artifacts.length > 0 && activeArtifactId === null) {
          selectArtifact(artifacts[0].id);
          break;
        }
      }
      if (
        activeArtifactId !== null &&
        !artifacts.some((artifact) => artifact.id === activeArtifactId)
      ) {
        activeArtifactId = null;
        resetDeleteArm();
        artifactFrame.hidden = true;
        artifactFrame.src = "about:blank";
        artifactPlaceholder.hidden = false;
        artifactPlaceholder.textContent = "Select an artifact to preview it.";
      }
      renderArtifactList();
      break;
    }
    case "artifact_preview":
      showArtifactPreview(message);
      break;
    case "busy":
      applyBusy(message.busy === true);
      if (!settingsModal.hidden) renderSettings();
      break;
    case "context":
      renderContext(message.context ?? null);
      break;
    case "sessions":
      sessions = Array.isArray(message.sessions) ? message.sessions : [];
      renderSessionList();
      break;
    case "providers": {
      const next = Array.isArray(message.providers) ? message.providers : [];
      if (next.length === 0 && providerStatuses.length > 0) break;
      providerStatuses = next;
      if (!settingsModal.hidden) renderModels();
      break;
    }
    case "model_changed":
      renderMeta(message.info);
      setStatus("ready", "ready");
      break;
    case "session":
      sessionModal.hidden = true;
      permissionModal.hidden = true;
      showQuestion(null);
      renderMeta(message.info);
      resetTranscript();
      renderHistory(message.history ?? []);
      showPermission(message.permission ?? null);
      applyBusy(false);
      renderSessionList();
      break;
    case "turn_start":
      if (!busy) startTurn();
      break;
    case "turn_done":
      endTurn();
      break;
    case "stopped":
      endTurn();
      break;
    case "error":
      if (!artifactCreateModal.hidden) {
        showArtifactCreateError(message.message ?? "Could not create the artifact.");
        break;
      }
      if (!settingsModal.hidden) {
        showSettingsError(message.message ?? "Something went wrong.");
        renderSettings();
      }
      showError(message.message ?? "Something went wrong.");
      break;
    default:
      break;
  }
}

function connect() {
  if (token.length === 0) {
    tokenModal.hidden = false;
    tokenInput.focus();
    return;
  }
  intentionalClose = false;
  setStatus("connecting", "offline");
  const scheme = location.protocol === "https:" ? "wss" : "ws";
  const url = `${scheme}://${location.host}/?token=${encodeURIComponent(token)}`;
  socket = new WebSocket(url);

  socket.addEventListener("open", () => setStatus("connected", "ready"));
  socket.addEventListener("message", (event) => {
    let message;
    try {
      message = JSON.parse(event.data);
    } catch {
      return;
    }
    handleMessage(message);
  });
  socket.addEventListener("close", () => {
    if (intentionalClose) return;
    failures += 1;
    setStatus("offline", "error");
    if (failures >= 3) {
      tokenModal.hidden = false;
      tokenInput.value = token;
      tokenInput.focus();
      return;
    }
    clearTimeout(reconnectTimer);
    reconnectTimer = setTimeout(connect, 1200);
  });
  socket.addEventListener("error", () => socket.close());
}

function sendPrompt() {
  const prompt = input.value.trim();
  if (prompt.length === 0 || busy) return;
  if (socket === null || socket.readyState !== WebSocket.OPEN) {
    showError("Not connected. Reconnecting…");
    connect();
    return;
  }
  addMessage("user", prompt);
  input.value = "";
  startTurn();
  socket.send(JSON.stringify({ type: "prompt", prompt }));
}

function normalizeToken(value) {
  const trimmed = value.trim();
  const hashIndex = trimmed.indexOf("#");
  if (hashIndex !== -1) {
    const params = new URLSearchParams(trimmed.slice(hashIndex + 1));
    const fromUrl = params.get("token");
    if (fromUrl) return fromUrl;
  }
  if (trimmed.startsWith("token=")) return trimmed.slice("token=".length);
  return trimmed;
}

function submitToken() {
  const value = normalizeToken(tokenInput.value);
  if (value.length === 0) return;
  token = value;
  history.replaceState(null, "", `#token=${encodeURIComponent(value)}`);
  failures = 0;
  tokenModal.hidden = true;
  connect();
}

tokenForm.addEventListener("submit", (event) => {
  event.preventDefault();
  submitToken();
});

sendButton.addEventListener("click", sendPrompt);
stopButton.addEventListener("click", () => {
  if (socket !== null && socket.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify({ type: "stop" }));
    setStatus("stopping", "busy");
  }
});

input.addEventListener("keydown", (event) => {
  if (event.key === "Enter" && !event.shiftKey) {
    event.preventDefault();
    sendPrompt();
  }
});

sessionsButton.addEventListener("click", () => {
  sessionModal.hidden = false;
  renderSessionList();
  if (socket !== null && socket.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify({ type: "sessions" }));
  }
});

newSessionButton.addEventListener("click", () => {
  sessionModal.hidden = true;
  setStatus("switching", "busy");
  if (socket !== null && socket.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify({ type: "new" }));
  }
});

window.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !settingsModal.hidden) {
    event.preventDefault();
    closeSettings();
    return;
  }
});

$("context-clear").addEventListener("click", () => {
  send({ type: "clear_context" });
});

$("trust-review").addEventListener("click", openTrustReview);

$("artifacts-button").addEventListener("click", openArtifacts);

$("artifacts-close").addEventListener("click", () => {
  artifactModal.hidden = true;
});

$("artifacts-refresh").addEventListener("click", () => {
  renderArtifactList();
  send({ type: "artifacts" });
});

$("artifacts-add").addEventListener("click", openArtifactCreate);

artifactCreateForm.addEventListener("submit", (event) => {
  event.preventDefault();
  const name = artifactCreateName.value.trim();
  const html = artifactCreateHtml.value;
  if (name.length === 0) {
    showArtifactCreateError("Enter a name.");
    return;
  }
  if (html.trim().length === 0) {
    showArtifactCreateError("Paste the artifact HTML.");
    return;
  }
  if (socket === null || socket.readyState !== WebSocket.OPEN) {
    showArtifactCreateError("Not connected to KeyCode.");
    return;
  }
  artifactCreateError.hidden = true;
  send({ type: "artifact_create", name, html });
});

$("artifact-create-cancel").addEventListener("click", closeArtifactCreate);
artifactCreateModal.addEventListener("click", (event) => {
  if (event.target === artifactCreateModal) closeArtifactCreate();
});

artifactsDelete.addEventListener("click", () => {
  if (activeArtifactId === null) return;
  if (!deleteArmed) {
    deleteArmed = true;
    artifactsDelete.textContent = "Confirm delete";
    artifactsDelete.classList.add("danger");
    deleteTimer = setTimeout(resetDeleteArm, 4000);
    return;
  }
  const id = activeArtifactId;
  resetDeleteArm();
  send({ type: "artifact_delete", id });
});

artifactModal.addEventListener("click", (event) => {
  if (event.target === artifactModal) artifactModal.hidden = true;
});

$("trust-accept").addEventListener("click", () => {
  sendTrust(true);
});

$("trust-cancel").addEventListener("click", () => {
  sendTrust(false);
});

trustModal.addEventListener("click", (event) => {
  if (event.target === trustModal) trustModal.hidden = true;
});

sessionForm.addEventListener("submit", (event) => {
  event.preventDefault();
  const action = pendingSessionAction;
  if (!action) return;
  const name = sessionFormInput.value.trim();
  sessionFormModal.hidden = true;
  pendingSessionAction = null;
  if (action.action === "rename") {
    if (name.length > 0) send({ type: "rename", id: action.id, name });
    return;
  }
  setStatus("forking", "busy");
  send({ type: "fork", id: action.id, ...(name.length > 0 ? { name } : {}) });
});

$("session-form-cancel").addEventListener("click", () => {
  sessionFormModal.hidden = true;
  pendingSessionAction = null;
});

sessionFormModal.addEventListener("click", (event) => {
  if (event.target === sessionFormModal) {
    sessionFormModal.hidden = true;
    pendingSessionAction = null;
  }
});

$("sessions-close").addEventListener("click", () => {
  sessionModal.hidden = true;
});

sessionModal.addEventListener("click", (event) => {
  if (event.target === sessionModal) sessionModal.hidden = true;
});

permissionModal.addEventListener("click", (event) => {
  const button = event.target instanceof HTMLElement ? event.target.closest("button[data-choice]") : null;
  if (button) resolvePermission(button.dataset.choice ?? "cancel");
});

questionForm.addEventListener("submit", (event) => {
  event.preventDefault();
  submitQuestion(false);
});

$("question-cancel").addEventListener("click", () => submitQuestion(true));

document.addEventListener("keydown", (event) => {
  if (permissionModal.hidden) return;
  const choice = {
    "1": "allow_once",
    "2": "allow_always",
    "3": "allow_session",
    "4": "deny",
    "5": "cancel",
  }[event.key];
  if (choice) {
    event.preventDefault();
    resolvePermission(choice);
  }
});

window.addEventListener("beforeunload", () => {
  intentionalClose = true;
  if (socket !== null) socket.close();
});

const hash = new URLSearchParams(location.hash.replace(/^#/, ""));
token = hash.get("token") ?? "";
if (token.length === 0) {
  tokenModal.hidden = false;
  tokenInput.focus();
} else {
  connect();
}
