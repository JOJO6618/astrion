// @ts-nocheck
import { t } from '@/locales';
import { usePolicyStore } from '../../../stores/policy';
import { useAstaStore } from '../../../stores/asta';
import './shared';

function canDropOnAsta() {
  const asta = useAstaStore();
  return !!asta.snapshot?.settings.enabled && !asta.resetBusy && !asta.uploading;
}

export const dragMethods = {
  handleDragEnter(event: DragEvent) {
    event.preventDefault();
    event.stopPropagation();
    // 检查是否包含文件
    if (event.dataTransfer?.types?.includes('Files')) {
      this.dragOverActive = !this.astaRoute || canDropOnAsta();
    }
  },
  handleDragOver(event: DragEvent) {
    event.preventDefault();
    event.stopPropagation();
  },
  handleDragLeave(event: DragEvent) {
    event.preventDefault();
    event.stopPropagation();
    // 只有当真正离开窗口时才关闭
    const rect = document.body.getBoundingClientRect();
    const x = event.clientX;
    const y = event.clientY;
    if (x <= rect.left || x >= rect.right || y <= rect.top || y >= rect.bottom) {
      this.dragOverActive = false;
    }
  },
  handleDrop(event: DragEvent) {
    event.preventDefault();
    event.stopPropagation();
    this.dragOverActive = false;

    // Asta owns its draft and uploads independently of the Agent connection.
    if (this.astaRoute) {
      const files = event.dataTransfer?.files;
      if (files?.length && canDropOnAsta()) void useAstaStore().attachFiles(Array.from(files));
      return;
    }

    if (!this.isConnected) {
      this.uiPushToast({
        title: t('appUi.notConnected'),
        message: t('appUi.waitForConnectionBeforeUpload'),
        type: 'warning'
      });
      return;
    }

    const policyStore = usePolicyStore();
    if (policyStore.uiBlocks?.block_upload) {
      this.uiPushToast({
        title: t('appUi.uploadDisabled'),
        message: t('appUi.uploadDisabledByAdmin'),
        type: 'warning'
      });
      return;
    }

    const files = event.dataTransfer?.files;
    if (!files || files.length === 0) {
      return;
    }

    // 处理拖拽的文件
    this.processDroppedFiles(Array.from(files));
  },
  async processDroppedFiles(files: File[]) {
    if (!files.length) return;

    // 分离图片和非图片文件
    const imageFiles = files.filter((file) => this.isImageFile(file));
    const videoFiles = files.filter((file) => this.isVideoFile(file));
    const otherFiles = files.filter((file) => !this.isImageFile(file) && !this.isVideoFile(file));

    if (otherFiles.length > 0) this.handleLocalGenericFiles(otherFiles);

    if (imageFiles.length) await this.handleLocalImageFiles(imageFiles);
    if (videoFiles.length) await this.handleLocalVideoFiles(videoFiles);
  },
  _boundDragEnter: null as ((e: DragEvent) => void) | null,
  _boundDragOver: null as ((e: DragEvent) => void) | null,
  _boundDragLeave: null as ((e: DragEvent) => void) | null,
  _boundDrop: null as ((e: DragEvent) => void) | null,
  setupDragAndDrop() {
    // 存储绑定后的函数以便后续移除
    this._boundDragEnter = this.handleDragEnter.bind(this);
    this._boundDragOver = this.handleDragOver.bind(this);
    this._boundDragLeave = this.handleDragLeave.bind(this);
    this._boundDrop = this.handleDrop.bind(this);

    // 使用 document.body 作为拖拽监听目标
    document.body.addEventListener('dragenter', this._boundDragEnter);
    document.body.addEventListener('dragover', this._boundDragOver);
    document.body.addEventListener('dragleave', this._boundDragLeave);
    document.body.addEventListener('drop', this._boundDrop);
  },
  teardownDragAndDrop() {
    if (this._boundDragEnter) {
      document.body.removeEventListener('dragenter', this._boundDragEnter);
    }
    if (this._boundDragOver) {
      document.body.removeEventListener('dragover', this._boundDragOver);
    }
    if (this._boundDragLeave) {
      document.body.removeEventListener('dragleave', this._boundDragLeave);
    }
    if (this._boundDrop) {
      document.body.removeEventListener('drop', this._boundDrop);
    }
    this._boundDragEnter = null;
    this._boundDragOver = null;
    this._boundDragLeave = null;
    this._boundDrop = null;
  }
};
