// 官网安装包和商店的地址统一取自页面链接，避免回退到不同版本。
const RELEASE_CONFIG = {
  version: "v0.2.0",
  baseUrl: "https://qisw.top/qpack",
  downloads: {
    "macos-arm64": "macOS (Apple Silicon)",
    "macos-x64": "macOS (Intel)",
    "windows-x64": "Windows",
  },
};

function showToast(message) {
  const toast = document.getElementById("toast");
  if (!toast) return;
  toast.textContent = message;
  toast.classList.add("show");
  clearTimeout(window.__qpackToastTimer);
  window.__qpackToastTimer = setTimeout(() => {
    toast.classList.remove("show");
  }, 2400);
}

function isWindows() {
  return /^Win/i.test(navigator.platform) || /Windows/i.test(navigator.userAgent);
}

async function detectPlatform() {
  if (isWindows()) return "windows-x64";
  if (!/^Mac/i.test(navigator.platform)) return null;

  // 两类 Mac 都可能报告 MacIntel。无法确定架构时，引导用户按芯片选择。
  try {
    const hints = await navigator.userAgentData?.getHighEntropyValues(["architecture"]);
    if (hints?.architecture === "arm") return "macos-arm64";
    if (hints?.architecture === "x86") return "macos-x64";
  } catch {
    // 浏览器可以禁用架构提示。
  }
  return null;
}

function formatBytes(bytes) {
  if (!Number.isFinite(bytes) || bytes <= 0) return "";
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(0)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

async function updateInstallerInfo(link, primaryBtn, primaryLabel) {
  // 只查询当前版本。服务器不支持 HEAD 或网络中断时，保留直接下载链接。
  let response;
  try {
    response = await fetch(link.href, { method: "HEAD" });
  } catch {
    return;
  }
  if (response.status === 404 || response.status === 410) {
    link.removeAttribute("href");
    link.setAttribute("aria-disabled", "true");
    link.textContent = "安装包暂不可用";
    if (primaryBtn) {
      primaryBtn.href = "#download";
      primaryLabel.textContent = "查看其他安装方式";
    }
    return;
  }
  if (!response.ok) return;
  const size = formatBytes(Number(response.headers.get("content-length")));
  if (!size) return;
  link.textContent = `${link.textContent.trim()} · ${size}`;
  if (primaryLabel) primaryLabel.textContent += ` · ${size}`;
}

async function initDownloads() {
  const detected = await detectPlatform();
  const primaryBtn = document.getElementById("primary-download-btn");
  const primaryLabel = document.getElementById("primary-download-label");
  const detectedHint = document.getElementById("detected-os-hint");
  const grid = document.getElementById("download-grid");

  if (detected) {
    detectedHint.innerHTML = `已识别 <strong>${RELEASE_CONFIG.downloads[detected]}</strong> · <a href="#download">查看其他平台</a>`;
    const card = grid.querySelector(`.dl-card[data-platform="${detected}"]`);
    grid.prepend(card);
    card.classList.add("highlighted");
    const badge = document.createElement("span");
    badge.className = "rec-badge";
    badge.textContent = "当前系统推荐";
    card.querySelector(".dl-head").appendChild(badge);
  } else if (/^Mac/i.test(navigator.platform)) {
    primaryLabel.textContent = "选择 macOS 安装包";
    detectedHint.innerHTML = '在「关于本机」中查看芯片或处理器 · <a href="#download">选择对应版本</a>';
  }

  for (const [key, name] of Object.entries(RELEASE_CONFIG.downloads)) {
    const link = document.getElementById(`dl-${key}`);
    const recommended = key === detected;
    link.classList.toggle("btn-primary", recommended);
    link.classList.toggle("btn-secondary", !recommended);

    // Windows 主入口始终前往商店，官网版本号和文件大小仅适用于离线包。
    if (key === "windows-x64") {
      if (recommended) {
        primaryBtn.href = link.href;
        primaryBtn.target = link.target;
        primaryBtn.rel = link.rel;
        primaryLabel.textContent = link.textContent.trim();
      }
      updateInstallerInfo(document.getElementById("dl-windows-x64-offline"));
    } else if (recommended) {
      primaryBtn.href = link.href;
      primaryLabel.textContent = `下载 ${name} ${RELEASE_CONFIG.version}`;
      updateInstallerInfo(link, primaryBtn, primaryLabel);
    } else {
      updateInstallerInfo(link);
    }
  }
}

/** 命令行一键安装卡片（支持 macOS curl / Windows PowerShell / Homebrew Cask） */
function initCliInstaller() {
  const cmdEl = document.getElementById("cli-install-cmd");
  const promptEl = document.getElementById("cli-install-prompt");
  const copyBtn = document.getElementById("cli-install-copy");
  const tabs = document.querySelectorAll(".cli-tab");
  if (!cmdEl || !copyBtn || !tabs.length) return;

  const { baseUrl } = RELEASE_CONFIG;
  const commands = {
    macos: { prompt: "$", cmd: `curl -fsSL ${baseUrl}/install.sh | bash` },
    windows: { prompt: "PS>", cmd: `Invoke-RestMethod ${baseUrl}/install.ps1 | Invoke-Expression` },
    brew: { prompt: "$", cmd: "brew install --cask qsw745/tap/qpack" },
  };

  const setActive = (os) => {
    const entry = commands[os] || commands.macos;
    tabs.forEach((t) => {
      t.classList.toggle("active", t.getAttribute("data-cli-os") === os);
    });
    if (promptEl) promptEl.textContent = entry.prompt;
    cmdEl.textContent = entry.cmd;
    copyBtn.setAttribute("data-copy", entry.cmd);
  };

  tabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      setActive(tab.getAttribute("data-cli-os") || "macos");
    });
  });

  const defaultOs = isWindows() ? "windows" : "macos";
  setActive(defaultOs);
}

/** 交互式预览窗口：中文编码切换对比 + 智能解压进度演示 */
function initShowcaseDemo() {
  const encBtns = document.querySelectorAll(".enc-btn");
  const nameNodes = document.querySelectorAll(".file-name b");
  const statusEl = document.getElementById("demo-status");
  const progressFill = document.getElementById("demo-progress-fill");

  encBtns.forEach((btn) => {
    btn.addEventListener("click", () => {
      const mode = btn.getAttribute("data-enc");
      encBtns.forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");

      nameNodes.forEach((node) => {
        const nextText = node.getAttribute(mode === "garbled" ? "data-garbled" : "data-utf8");
        if (nextText) node.textContent = nextText;
      });

      if (statusEl) {
        statusEl.firstElementChild.textContent =
          mode === "garbled"
            ? "演示 · 用错误的编码读取中文文件名"
            : "演示 · 切换到正确的编码，显示中文文件名";
      }
    });
  });

  const extractBtn = document.getElementById("demo-extract-btn");
  if (extractBtn && statusEl) {
    extractBtn.addEventListener("click", () => {
      if (progressFill) {
        progressFill.style.width = "35%";
        setTimeout(() => { progressFill.style.width = "100%"; }, 140);
        setTimeout(() => { progressFill.style.width = "0%"; }, 900);
      }
      statusEl.firstElementChild.textContent =
        "已智能解压至「2026项目交付资料包/」（自动清理 3 个 .DS_Store / __MACOSX 冗余文件）";
      showToast("智能解压完成：已自动防套娃并过滤系统垃圾文件");
    });
  }
}

/** 一键复制命令行 */
function initCopyButtons() {
  document.querySelectorAll("[data-copy]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const text = btn.getAttribute("data-copy") || "";
      try {
        await navigator.clipboard.writeText(text);
        showToast(`已复制：${text}`);
      } catch {
        showToast("请手动选中命令复制");
      }
    });
  });
}

/** 深浅色主题切换 */
function initTheme() {
  const root = document.documentElement;
  const saved = localStorage.getItem("qpack-website-theme");
  const prefersDark = window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches;
  root.setAttribute("data-theme", saved || (prefersDark ? "dark" : "light"));

  const toggle = document.getElementById("theme-toggle");
  if (toggle) {
    toggle.addEventListener("click", () => {
      const next = root.getAttribute("data-theme") === "dark" ? "light" : "dark";
      root.setAttribute("data-theme", next);
      localStorage.setItem("qpack-website-theme", next);
    });
  }
}

/** 导航栏滚动微阴影 + 元素平滑入场动画 */
function initScrollEffects() {
  const navbar = document.getElementById("navbar");
  if (navbar) {
    const onScroll = () => navbar.classList.toggle("scrolled", window.scrollY > 12);
    window.addEventListener("scroll", onScroll, { passive: true });
    onScroll();
  }

  const revealEls = document.querySelectorAll(".reveal");
  if (!("IntersectionObserver" in window)) {
    revealEls.forEach((el) => el.classList.add("is-visible"));
    return;
  }
  const observer = new IntersectionObserver(
    (entries) => {
      entries.forEach((entry) => {
        if (entry.isIntersecting) {
          entry.target.classList.add("is-visible");
          observer.unobserve(entry.target);
        }
      });
    },
    { threshold: 0.08, rootMargin: "0px 0px -24px 0px" }
  );
  revealEls.forEach((el) => observer.observe(el));
}

initTheme();
initDownloads();
initCliInstaller();
initShowcaseDemo();
initCopyButtons();
initScrollEffects();
