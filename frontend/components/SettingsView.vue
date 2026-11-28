<script setup lang="ts">
/**
 * 通用偏好、检测目标及关于信息页面。
 *
 * @author lhy
 */

import { getVersion } from "@tauri-apps/api/app";
import { notify } from "../notifications";
import { ref, watch } from "vue";
import { isTauri } from "@tauri-apps/api/core";
import {
  Sun,
  Moon,
  Monitor,
  Power,
  PanelBottom,
  Github,
  Globe,
  MessageSquare,
  ArrowRightLeft,
  ExternalLink,
  RefreshCw,
  Download,
} from "lucide-vue-next";
import {
  preferences,
  settingsBusy,
  settingsError,
  updatePreferences,
} from "../composables/usePreferences";
import {
  installUpdate,
  updateInstallFailed,
  updateProgress,
} from "../composables/useAppUpdate";
import { api, type UpdateSource, type UpdateInfo } from "../api";
import { t, type Language } from "../i18n";
const appVersion = ref("");
if (isTauri())
  void getVersion().then((value) => {
    appVersion.value = value;
  });
const tab = ref<"general" | "about">("general");
const updateSource = ref<UpdateSource>("auto");
watch(updateSource, () => {
  update.value = null;
  void check(true);
});
const updateError = ref("");
const checking = ref(false),
  update = ref<UpdateInfo | null>(null);
const customInternal = ref(!!preferences.value.internalProbeTarget);
const internalTarget = ref(preferences.value.internalProbeTarget);
const externalTarget = ref(preferences.value.externalProbeTarget);
watch(preferences, (p) => {
  customInternal.value = !!p.internalProbeTarget;
  internalTarget.value = p.internalProbeTarget;
  externalTarget.value = p.externalProbeTarget;
});
/**
 * 校验编辑后的 IPv4 目标并提交保存，内网空值表示使用网关。
 *
 * @param field 需要保存的检测目标字段
 * @param text 待校验地址或通知内容
 * @author lhy
 */
function saveTarget(
  field: "internalProbeTarget" | "externalProbeTarget",
  text: string,
) {
  const value = text.trim();
  const parts = value.split(".");
  const valid =
    parts.length === 4 &&
    parts.every((p) => /^(0|[1-9]\d{0,2})$/.test(p) && Number(p) <= 255) &&
    Number(parts[0]) > 0 &&
    Number(parts[0]) < 224 &&
    Number(parts[0]) !== 127;
  if (!(field === "internalProbeTarget" && !value) && !valid) {
    settingsError.value = t("invalidProbeIp");
    notify(settingsError.value, "error");
    return;
  }
  void updatePreferences({ [field]: value });
}
const languages: [Language, string][] = [
  ["zh-CN", "简体中文"],
  ["zh-TW", "繁體中文"],
  ["en", "English"],
  ["ja", "日本語"],
];
/**
 * 打开固定项目链接，浏览器预览或打开失败时显示错误通知。
 *
 * @param target 固定链接标识或检测目标地址
 * @author lhy
 */
async function link(
  target: "gitee" | "github" | "website" | "changelog" | "download" | "issues",
) {
  try {
    if (!isTauri()) throw new Error(t("preview"));
    await api.openLink(target);
  } catch (e) {
    notify(String(e), "error");
  }
}
/**
 * 检查更新并保留新版入口，手动检查时额外显示结果通知。
 *
 * @author lhy
 */
async function check(manual: boolean) {
  if (checking.value || updateProgress.value) return;
  checking.value = true;
  updateError.value = "";
  try {
    if (!isTauri()) throw new Error(t("preview"));
    update.value = await api.checkUpdate(updateSource.value);
    if (!manual) return;
    notify(
      update.value.available
        ? t("newVersion", { version: update.value.latest })
        : t(update.value.published ? "upToDate" : "noRelease"),
      update.value.available ? "info" : "success",
      update.value.available && !update.value.canInstall
        ? {
            label: t("download"),
            /**
             * 执行用户点击下载通知后打开发布页的操作。
             *
             * @author lhy
             */
            run: () => {
              void link("download");
            },
          }
        : undefined,
    );
  } catch (e) {
    updateError.value = String(e);
    update.value = null;
    if (manual) notify(String(e), "error");
  } finally {
    checking.value = false;
  }
}

watch(tab, (value) => {
  if (value === "about" && isTauri() && !update.value) void check(false);
});
</script>
<template>
  <div class="settings-tabs" role="group" :aria-label="t('settings')">
    <button
      v-for="item in ['general', 'about'] as const"
      :key="item"
      :aria-pressed="tab === item"
      @click="tab = item"
    >
      {{ t(item) }}
    </button>
  </div>
  <section v-if="tab === 'general'" class="settings-body general-settings">
    <h2 class="settings-section-title">
      <Monitor :size="16" />{{ t("appearanceGroup") }}
    </h2>
    <div class="settings-group">
      <div class="setting-section">
        <div class="setting-copy">
          <h3>{{ t("language") }}</h3>
          <p>{{ t("languageHelp") }}</p>
        </div>
        <div class="segmented" role="group" :aria-label="t('language')">
          <button
            v-for="[value, label] in languages"
            :key="value"
            :aria-pressed="preferences.language === value"
            :disabled="settingsBusy"
            @click="updatePreferences({ language: value })"
          >
            {{ label }}
          </button>
        </div>
      </div>
      <div class="setting-section">
        <div class="setting-copy">
          <h3>{{ t("theme") }}</h3>
          <p>{{ t("themeHelp") }}</p>
        </div>
        <div class="segmented" role="group" :aria-label="t('theme')">
          <button
            v-for="value in ['light', 'dark', 'system'] as const"
            :key="value"
            :aria-pressed="preferences.theme === value"
            :disabled="settingsBusy"
            @click="updatePreferences({ theme: value })"
          >
            <Sun v-if="value === 'light'" :size="15" /><Moon
              v-else-if="value === 'dark'"
              :size="15"
            /><Monitor v-else :size="15" />{{ t(value) }}
          </button>
        </div>
      </div>
    </div>
    <h2 class="settings-section-title">
      <PanelBottom :size="16" />{{ t("startupWindowGroup") }}
    </h2>
    <div class="settings-group">
      <div class="setting-row">
        <div class="setting-icon"><Power :size="19" /></div>
        <div>
          <h3>{{ t("autoStart") }}</h3>
          <p>{{ t("autoStartHelp") }}</p>
        </div>
        <button
          class="toggle"
          role="switch"
          :aria-label="t('autoStart')"
          :aria-checked="preferences.autoStart"
          :disabled="settingsBusy || !isTauri()"
          @click="updatePreferences({ autoStart: !preferences.autoStart })"
        >
          <span />
        </button>
      </div>
      <div class="setting-section">
        <div class="setting-copy">
          <h3>{{ t("closeBehavior") }}</h3>
          <p>{{ t("trayHint") }}</p>
        </div>
        <div class="segmented" role="group" :aria-label="t('closeBehavior')">
          <button
            v-for="[value, label] in [
              [null, 'askOnClose'],
              [true, 'hideToTray'],
              [false, 'exitProgram'],
            ] as const"
            :key="label"
            :aria-pressed="preferences.closeToTray === value"
            :disabled="settingsBusy || !isTauri()"
            @click="updatePreferences({ closeToTray: value })"
          >
            {{ t(label) }}
          </button>
        </div>
      </div>
    </div>
    <h2 class="settings-section-title">
      <Globe :size="16" />{{ t("probeSettings") }}
    </h2>
    <div class="settings-group probe-settings">
      <div class="setting-section">
        <div class="setting-copy">
          <h3>{{ t("internalProbe") }}</h3>
          <p>{{ t("probeHelp") }}</p>
        </div>
        <div class="probe-fields">
          <select
            :aria-label="t('internalProbeMode')"
            :disabled="settingsBusy"
            :value="customInternal ? 'custom' : 'auto'"
            @change="
              ($event.target as HTMLSelectElement).value === 'auto'
                ? ((customInternal = false),
                  updatePreferences({ internalProbeTarget: '' }))
                : (customInternal = true)
            "
          >
            <option value="auto">{{ t("gatewayProbe") }}</option>
            <option value="custom">{{ t("customProbe") }}</option>
          </select>
          <input
            v-if="customInternal"
            v-model="internalTarget"
            :aria-label="t('internalProbe')"
            :disabled="settingsBusy"
            placeholder="10.0.0.1"
            @change="saveTarget('internalProbeTarget', internalTarget)"
          />
        </div>
      </div>
      <div class="setting-section">
        <div class="setting-copy">
          <h3>{{ t("externalProbe") }}</h3>
          <p>{{ t("probeHelp") }}</p>
        </div>
        <div class="probe-fields">
          <input
            v-model="externalTarget"
            :aria-label="t('externalProbe')"
            :disabled="settingsBusy"
            @change="saveTarget('externalProbeTarget', externalTarget)"
          /><button
            class="button secondary"
            :disabled="settingsBusy"
            @click="updatePreferences({ externalProbeTarget: '223.5.5.5' })"
          >
            {{ t("resetProbe") }}
          </button>
        </div>
      </div>
    </div>
    <p v-if="!isTauri()" class="settings-help">{{ t("previewSettings") }}</p>
  </section>
  <section v-else class="settings-body about-page">
    <section class="about-identity">
      <div class="about-brand">
        <div class="about-logo">
          <ArrowRightLeft :size="30" aria-hidden="true" />
        </div>
        <div>
          <h2>SplitRoute</h2>
          <span class="version-badge"
            >{{ t("version") }} v{{ appVersion }}</span
          >
        </div>
      </div>
      <p>{{ t("productDescription") }}</p>
    </section>

    <section
      class="about-update-panel"
      :aria-busy="checking || !!updateProgress"
    >
      <div class="about-update-heading">
        <div class="about-update-status" role="status" aria-live="polite">
          <h3>{{ t("softwareUpdate") }}</h3>
          <p>
            {{
              checking
                ? t("checking")
                : updateError
                  ? t("updateCheckFailed")
                  : update?.available
                    ? t("newVersion", { version: update.latest })
                    : update
                      ? t("upToDate")
                      : t("updateHelp")
            }}
          </p>
        </div>
        <button
          class="button secondary"
          :disabled="checking || !!updateProgress"
          @click="check(true)"
        >
          <RefreshCw
            :size="14"
            :class="{ spinning: checking }"
            aria-hidden="true"
          />{{ t("checkUpdate") }}
        </button>
      </div>
      <p v-if="updateError" class="about-update-error" role="alert">
        {{ updateError }}
      </p>
      <div class="about-source-row">
        <div>
          <h3>{{ t("updateSource") }}</h3>
          <p>{{ t("updateSourceHelp") }}</p>
        </div>
        <div
          class="source-options"
          role="group"
          :aria-label="t('updateSource')"
        >
          <button
            v-for="source in ['auto', 'gitee', 'github'] as const"
            :key="source"
            :aria-pressed="updateSource === source"
            :disabled="checking || !!updateProgress"
            @click="updateSource = source"
          >
            {{
              source === "auto"
                ? t("auto")
                : source === "gitee"
                  ? "Gitee"
                  : "GitHub"
            }}
          </button>
        </div>
      </div>
      <div
        v-if="update?.available || updateProgress"
        class="about-update-actions"
      >
        <button
          v-if="update?.canInstall || updateProgress"
          class="button primary"
          :disabled="!!updateProgress"
          @click="installUpdate(updateSource, update!.latest)"
        >
          <Download :size="14" aria-hidden="true" />{{
            t(
              updateProgress?.installing
                ? "installingUpdate"
                : updateProgress
                  ? "downloadingUpdate"
                  : "installUpdate",
            )
          }}
        </button>
        <button
          v-if="
            update?.available &&
            !updateProgress &&
            (!update.canInstall || updateInstallFailed)
          "
          class="button secondary"
          @click="link('download')"
        >
          <ExternalLink :size="14" aria-hidden="true" />{{ t("download") }}
        </button>
        <progress
          v-if="updateProgress && !updateProgress.installing"
          :value="updateProgress.total ? updateProgress.downloaded : undefined"
          :max="updateProgress.total || 1"
          :aria-label="t('downloadingUpdate')"
        />
      </div>
    </section>

    <section class="about-community-panel">
      <div class="about-community-heading">
        <div>
          <h3>{{ t("sourceRepository") }}</h3>
          <p>{{ t("repositoryHelp") }}</p>
        </div>
        <span class="about-author">{{ t("author") }} · zorvilo</span>
      </div>
      <div class="repository-links">
        <button class="repository-link" @click="link('gitee')">
          <Globe :size="20" aria-hidden="true" /><span
            ><strong>Gitee</strong><small>liuliang6666/split-route</small></span
          ><ExternalLink :size="14" aria-hidden="true" />
        </button>
        <button class="repository-link" @click="link('github')">
          <Github :size="20" aria-hidden="true" /><span
            ><strong>GitHub</strong><small>zorvilo/SplitRoute</small></span
          ><ExternalLink :size="14" aria-hidden="true" />
        </button>
      </div>
      <div class="about-resource-links">
        <button class="button secondary" @click="link('website')">
          <Globe :size="14" aria-hidden="true" />{{ t("homepage") }}
        </button>
        <button class="button secondary" @click="link('changelog')">
          <ExternalLink :size="14" aria-hidden="true" />{{ t("changelog") }}
        </button>
        <button class="button secondary" @click="link('issues')">
          <MessageSquare :size="14" aria-hidden="true" />{{ t("feedback") }}
        </button>
      </div>
    </section>
  </section>
</template>

<style scoped>
.about-page {
  display: grid;
  gap: 18px;
}
.about-page .button {
  min-height: 32px;
  padding: 6px 12px;
  font-size: 12px;
  border-radius: 7px;
}
.about-identity {
  padding: 8px 4px 2px;
}
.about-identity > p {
  color: var(--muted);
  margin: 14px 0 0;
  line-height: 1.65;
}
.about-update-panel,
.about-community-panel {
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 20px;
  background: var(--surface);
}
h3 {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
}
.about-update-heading,
.about-community-heading,
.about-source-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 18px;
}
.about-update-status p,
.about-source-row p,
.about-community-heading p {
  margin: 6px 0 0;
  color: var(--muted);
  font-size: 12px;
  line-height: 1.6;
}
.about-update-heading > button {
  flex-shrink: 0;
}
.about-source-row {
  border-top: 1px solid var(--border);
  margin-top: 18px;
  padding-top: 18px;
}
.source-options {
  display: inline-flex;
  flex-shrink: 0;
  padding: 3px;
  border: 1px solid var(--border);
  border-radius: 9px;
  background: var(--quiet);
  gap: 3px;
}
.source-options button {
  border: 0;
  background: transparent;
  color: var(--muted);
  border-radius: 6px;
  min-height: 30px;
  padding: 5px 14px;
  cursor: pointer;
  font: inherit;
  font-size: 12px;
}
.source-options button[aria-pressed="true"] {
  background: var(--surface);
  color: var(--blue);
  box-shadow: 0 1px 3px #00000012;
}
.source-options button:disabled {
  opacity: 0.55;
  cursor: default;
}
.about-update-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  align-items: center;
  margin-top: 18px;
}
.about-update-actions progress {
  flex-basis: 100%;
  width: 100%;
  accent-color: var(--blue);
}
.about-update-error {
  color: #d14343;
  font-size: 12px;
  overflow-wrap: anywhere;
}
.about-author {
  color: var(--muted);
  font-size: 12px;
  white-space: nowrap;
}
.repository-links {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
  margin-top: 16px;
}
.repository-link {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 14px;
  border: 1px solid var(--border);
  border-radius: 9px;
  background: var(--surface);
  color: var(--ink);
  text-align: left;
  cursor: pointer;
  font: inherit;
  min-width: 0;
}
.repository-link:hover {
  background: var(--quiet);
  border-color: var(--blue);
}
.repository-link span {
  flex: 1;
  min-width: 0;
}
.repository-link strong {
  display: block;
  font-size: 13px;
  font-weight: 600;
}
.repository-link small {
  display: block;
  margin-top: 5px;
  color: var(--muted);
  font-size: 11px;
  overflow-wrap: anywhere;
}
.about-resource-links {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 16px;
}
.source-options button:focus-visible,
.repository-link:focus-visible {
  outline: 2px solid var(--blue);
  outline-offset: 3px;
}
@media (max-width: 900px) {
  .about-source-row {
    align-items: flex-start;
    flex-direction: column;
    gap: 12px;
  }
}
@media (max-width: 620px) {
  .repository-links {
    grid-template-columns: 1fr;
  }
  .about-community-heading {
    align-items: flex-start;
    flex-direction: column;
    gap: 8px;
  }
}
</style>
