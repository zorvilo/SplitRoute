/**
 * 保存应用级的安装进度，切换页面时继续显示本次更新。
 *
 * @author lhy
 */
import { ref } from "vue";
import { api, type UpdateSource, type UpdateProgress } from "../api";
import { notify } from "../notifications";

export const updateProgress = ref<UpdateProgress | null>(null);
export const updateInstallFailed = ref(false);

/**
 * 在用户确认后执行更新，失败时保留手动下载入口。
 *
 * @author lhy
 */
export async function installUpdate(source: UpdateSource, version: string) {
  if (updateProgress.value) return;
  updateInstallFailed.value = false;
  updateProgress.value = { downloaded: 0, total: null, installing: false };
  try {
    await api.installUpdate(
      (progress) => {
        updateProgress.value = progress;
      },
      source,
      version,
    );
  } catch (e) {
    updateInstallFailed.value = true;
    notify(String(e), "error");
  } finally {
    updateProgress.value = null;
  }
}
