# Run with a Vite server on port 4178 and Python Playwright installed.
from playwright.sync_api import sync_playwright


with sync_playwright() as p:
    browser = p.chromium.launch(headless=True)
    page = browser.new_page(viewport={"width": 1440, "height": 900})
    page.add_init_script('''
      const videos = ['one.mp4', 'two.mp4'].map(relativePath => ({relativePath, hasSrt:true, hasOutput:false, addedAt:1}));
      const config = {projectRoot:'/project', azureKey:'key', azureRegion:'southeastasia', azureVoice:'voice', azureVoiceStyle:'', ttsProvider:'azure', vieneuVoice:'Hữu Quân', vieneuSteps:16, vieneuFavorites:[], vieneuTurboVoice:'Hải Đăng', vieneuTurboBatchSize:8, vieneuTurboFavorites:[], livePlayback:true, geminiKeys:'', aiProvider:'gemini', geminiModel:'model', aiBaseUrl:'', aiModel:'', aiApiKey:'', playlists:[]};
      window.testLive = {id:'live-1', jobId:'job-1', video:'one.mp4', playback:{videoPath:'/one.mp4', cues:[]}, clips:[], bufferedThrough:null, generationDone:false, saveVideo:false, background:false, decisionMade:false, outputSaved:false, error:null};
      window.decisions = []; window.finished = []; window.closeCalls = [];
      HTMLMediaElement.prototype.play = function() { return Promise.resolve(); };
      HTMLMediaElement.prototype.load = function() {};
      window.__TAURI_INTERNALS__ = {transformCallback: () => 1, unregisterCallback: () => {}, convertFileSrc: () => 'data:video/mp4;base64,', invoke: async (cmd,args) => {
        if (cmd === 'get_config') return config;
        if (cmd === 'get_ffmpeg_status') return {ready:true,path:'ffmpeg',message:'OK'};
        if (cmd === 'scan_videos') return videos;
        if (cmd === 'start_dub') return 'job-1';
        if (cmd === 'get_live_playback') return {...window.testLive};
        if (cmd === 'set_live_save') { window.testLive.saveVideo = args.save; return; }
        if (cmd === 'decide_live_save') {
          window.decisions.push([args.liveId, args.save]);
          if (window.failSave) throw 'save failed';
          window.testLive.saveVideo = args.save; window.testLive.decisionMade = true; return;
        }
        if (cmd === 'finish_live_playback') { window.finished.push(args.liveId); return; }
        if (cmd === 'close_live_playback') { window.closeCalls.push([args.liveId,args.keepProcessing]); window.testLive.background = true; return; }
        if (cmd === 'plugin:event|listen') return 1;
        return null;
      }};
    ''')

    def start():
        page.goto('http://127.0.0.1:4178', wait_until='networkidle')
        page.get_by_role('checkbox', name='Chọn one.mp4').check()
        page.get_by_role('checkbox', name='Chọn two.mp4').check()
        page.get_by_role('button', name='Dub 2').click()
        page.get_by_role('dialog', name='Trình phát trực tiếp').wait_for()

    start()
    assert page.get_by_role('button', name='Lưu ngay').count() == 0
    page.evaluate('window.testLive.generationDone = true')
    page.get_by_text('Đã tạo xong giọng. Bạn có thể lưu video ngay.').wait_for()
    page.get_by_role('button', name='Lưu ngay').click()
    page.wait_for_function('window.decisions.length === 1')
    assert page.evaluate('window.decisions') == [['live-1', True]]
    page.get_by_text('Đang lưu video…').wait_for()
    assert page.get_by_role('dialog', name='Trình phát trực tiếp').is_visible()
    page.evaluate('window.testLive.outputSaved = true')
    page.get_by_text('Đã lưu video vào thư mục outputs.').wait_for()
    assert page.get_by_role('dialog', name='Trình phát trực tiếp').is_visible()
    page.locator('.library-player-overlay video').dispatch_event('ended')
    page.wait_for_function("window.finished.includes('live-1')")
    page.evaluate("window.testLive = {...window.testLive, id:'live-2', video:'two.mp4', playback:{videoPath:'/two.mp4',cues:[]}, generationDone:false, decisionMade:false, outputSaved:false, saveVideo:false}")
    page.get_by_role('region', name='Trình phát two').wait_for()
    assert page.get_by_role('button', name='Lưu ngay').count() == 0

    page.evaluate('window.testLive.generationDone = true; window.failSave = true')
    page.get_by_role('button', name='Lưu ngay').click()
    page.wait_for_function('window.decisions.length === 2')
    page.get_by_role('alert').filter(has_text='Không thể chốt lựa chọn lưu').wait_for()
    page.get_by_role('button', name='Lưu ngay').wait_for(state='visible')
    page.evaluate('window.failSave = false')
    page.get_by_role('button', name='Lưu ngay').click()
    page.wait_for_function('window.decisions.length === 3 && window.testLive.decisionMade')
    page.get_by_role('button', name='Đóng trình phát').click()
    page.wait_for_function('window.closeCalls.length === 1')
    assert page.evaluate('window.closeCalls') == [['live-2', True]]

    page.reload(wait_until='networkidle')
    page.get_by_role('checkbox', name='Chọn one.mp4').check()
    page.get_by_role('button', name='Dub 1').click()
    page.get_by_role('dialog', name='Trình phát trực tiếp').wait_for()
    page.locator('.library-player-overlay video').dispatch_event('ended')
    page.evaluate('window.testLive.generationDone = true')
    page.get_by_role('heading', name='Lưu video đã lồng tiếng?').wait_for()
    page.get_by_role('button', name='Không lưu').click()
    page.wait_for_function('window.decisions.length === 1')
    assert page.evaluate('window.decisions') == [['live-1', False]]
    browser.close()
