import { AbilityConstant, UIAbility, Want } from '@kit.AbilityKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { window } from '@kit.ArkUI';
import { BusinessError, pasteboard } from '@kit.BasicServicesKit';
import { util } from '@kit.ArkTS';
import makepad from 'libmakepad.so'
import {ArkGlue} from '../makepad/makepad'

// Any app can start this exported ability with any parameters, and Makepad
// turns each `makepad.<NAME>` launch parameter into the environment variables
// MAKEPAD_<NAME> and <NAME>: test hooks, provisioning, a Studio connection,
// or any other variable Home reads. Only --dev-mode sets this to true.
// The interactive --studio-tools build leaves forwarding off.
const FORWARD_LAUNCH_PARAMETERS: boolean = false;

export default class EntryAbility extends UIAbility {
  private studioReview: boolean = false;
  private reportAvoidArea: (() => void) | undefined = undefined;

  onCreate(want: Want, launchParam: AbilityConstant.LaunchParam): void {
    let x = ArkGlue.initInstance(this.context);
    const parameters: Record<string, string> = {};
    if (FORWARD_LAUNCH_PARAMETERS) {
      for (const key of Object.keys(want.parameters ?? {})) {
        const value = want.parameters?.[key];
        if (key.startsWith('makepad.') && typeof value === 'string') {
          parameters[key] = value;
        }
      }
    }
    x.launchParameters = JSON.stringify(parameters);
    this.studioReview = (parameters['makepad.STUDIO_BUILD'] ?? '').length > 0;
    makepad.onCreate(x);
    hilog.info(0x0000, 'testTag', '%{public}s', 'Ability onCreate');
  }

  onNewWant(want: Want, _launchParam: AbilityConstant.LaunchParam): void {
    if (!FORWARD_LAUNCH_PARAMETERS) {
      return;
    }
    const decodeB64 = (raw: string): string => {
      const helper = new util.Base64Helper();
      const bytes = helper.decodeSync(raw);
      return util.TextDecoder.create('utf-8').decodeToString(bytes);
    };
    const clipB64 = want.parameters?.['makepad.CLIPBOARD_B64'];
    if (typeof clipB64 === 'string' && clipB64.length > 0) {
      try {
        const clipText = decodeB64(clipB64);
        const data = pasteboard.createData(pasteboard.MIMETYPE_TEXT_PLAIN, clipText);
        pasteboard.getSystemPasteboard().setData(data).catch((e: BusinessError) => {
          hilog.warn(0x0000, 'testTag', 'pasteboard setData failed: %{public}d', e.code);
        });
      } catch (e) {
        hilog.warn(0x0000, 'testTag', 'clipboard b64 decode failed: %{public}s', JSON.stringify(e));
      }
    }
    let pasteText: string | undefined = undefined;
    const rawPaste = want.parameters?.['makepad.PASTE_TEXT'];
    if (typeof rawPaste === 'string' && rawPaste.length > 0) {
      pasteText = rawPaste;
    }
    const pasteB64 = want.parameters?.['makepad.PASTE_B64'];
    if (typeof pasteB64 === 'string' && pasteB64.length > 0) {
      try {
        pasteText = decodeB64(pasteB64);
      } catch (e) {
        hilog.warn(0x0000, 'testTag', 'paste b64 decode failed: %{public}s', JSON.stringify(e));
      }
    }
    if (pasteText !== undefined && pasteText.length > 0) {
      ArkGlue.getInstance().xComponentContext?.handleInsertTextEvent(pasteText);
    }
  }

  onDestroy(): void {
    ArkGlue.getInstance().setLocationForeground(false);
    hilog.info(0x0000, 'testTag', '%{public}s', 'Ability onDestroy');
  }

  onWindowStageCreate(windowStage: window.WindowStage): void {
    // Main window is created, set main page for this ability
    hilog.info(0x0000, 'testTag', '%{public}s', 'Ability onWindowStageCreate');

    // Studio input reaches the native app rather than the OS input dispatcher,
    // so it does not reset the device's screen timeout during a review session.
    if (this.studioReview) {
      windowStage.getMainWindow().then((mainWindow) => {
        mainWindow.setWindowKeepScreenOn(true, (err) => {
          if (err.code) {
            hilog.warn(0x0000, 'testTag', 'Studio keep-screen-on failed: %{public}d', err.code);
          }
        });
      });
    }

    windowStage.loadContent('pages/Index', (err) => {
      if (err.code) {
        hilog.error(0x0000, 'testTag', 'Failed to load the content. Cause: %{public}s', JSON.stringify(err) ?? '');
        return;
      }
      hilog.info(0x0000, 'testTag', 'Succeeded in loading the content.');
      // A cold launch can leave a desktop title bar under the system status
      // bar even in full screen. ArkUI accepts this change only after load.
      try {
        const mainWindow = windowStage.getMainWindowSync();
        if (mainWindow.getWindowStatus() === window.WindowStatusType.FULL_SCREEN) {
          mainWindow.setWindowDecorVisible(false);
        }
      } catch (e) {
        hilog.warn(0x0000, 'testTag', 'window decoration unavailable: %{public}s', JSON.stringify(e));
      }
      this.reportAvoidArea?.();
    });

    // Edge-to-edge full screen for iOS-style phone layout: the XComponent fills
    // the entire display so the iOS wallpaper extends seamlessly behind the
    // transparent status bar and navigation indicator, while real system avoid
    // areas reach the shell as safe-area insets.
    windowStage.getMainWindow().then((mainWindow) => {
      mainWindow.setWindowLayoutFullScreen(true).catch((e: BusinessError) => {
        hilog.warn(0x0000, 'testTag', 'layout full screen failed: %{public}d', e.code);
      });
      mainWindow.setSpecificSystemBarEnabled('status', true).catch((e: BusinessError) => {
        hilog.warn(0x0000, 'testTag', 'show status bar failed: %{public}d', e.code);
      });
      mainWindow.setSpecificSystemBarEnabled('navigationIndicator', true).catch((e: BusinessError) => {
        hilog.warn(0x0000, 'testTag', 'show navigation indicator failed: %{public}d', e.code);
      });
      const applySystemBars = (darkIcons: boolean) => {
        mainWindow.setWindowSystemBarProperties({
          statusBarColor: '#00000000',
          navigationBarColor: '#00000000',
          statusBarContentColor: darkIcons ? '#000000' : '#FFFFFF',
          navigationBarContentColor: darkIcons ? '#3C3C43' : '#EBEBF5'
        }).catch((e: BusinessError) => {
          hilog.warn(0x0000, 'testTag', 'system bar properties failed: %{public}d', e.code);
        });
      };
      applySystemBars(false);
      ArkGlue.getInstance().setStatusBarHandler(applySystemBars);
      const report = () => {
        try {
          const system = mainWindow.getWindowAvoidArea(window.AvoidAreaType.TYPE_SYSTEM);
          const nav = mainWindow.getWindowAvoidArea(window.AvoidAreaType.TYPE_NAVIGATION_INDICATOR);
          const cutout = mainWindow.getWindowAvoidArea(window.AvoidAreaType.TYPE_CUTOUT);
          ArkGlue.getInstance().setAvoidArea(
            Math.max(system.topRect.height, nav.topRect.height, cutout.topRect.height),
            Math.max(system.rightRect.width, nav.rightRect.width, cutout.rightRect.width),
            Math.max(system.bottomRect.height, nav.bottomRect.height, cutout.bottomRect.height),
            Math.max(system.leftRect.width, nav.leftRect.width, cutout.leftRect.width));
        } catch (e) {
          hilog.warn(0x0000, 'testTag', 'avoid area query failed: %{public}s', JSON.stringify(e));
        }
      };
      this.reportAvoidArea = report;
      mainWindow.on('avoidAreaChange', () => report());
      report();
    }).catch((e: BusinessError) => {
      hilog.warn(0x0000, 'testTag', 'main window unavailable: %{public}d', e.code);
    });
  }

  onWindowStageDestroy(): void {
    // Main window is destroyed, release UI related resources
    hilog.info(0x0000, 'testTag', '%{public}s', 'Ability onWindowStageDestroy');
  }

  onForeground(): void {
    ArkGlue.getInstance().setLocationForeground(true);
    this.reportAvoidArea?.();
    // Ability has brought to foreground
    hilog.info(0x0000, 'testTag', '%{public}s', 'Ability onForeground');
  }

  onBackground(): void {
    ArkGlue.getInstance().setLocationForeground(false);
    // Ability has back to background
    hilog.info(0x0000, 'testTag', '%{public}s', 'Ability onBackground');
  }
};
