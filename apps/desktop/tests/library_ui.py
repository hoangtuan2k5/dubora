# Run with a Vite server on port 4178 and Python Playwright installed.
# The Tauri API is mocked; no project files are deleted.
from playwright.sync_api import sync_playwright

with sync_playwright() as p:
    browser = p.chromium.launch(headless=True)
    page = browser.new_page(viewport={"width": 1440, "height": 900})
    page.add_init_script('''
      window.testVideos = ['one.mp4', 'two.mp4', 'three.mp4'].map(relativePath => ({relativePath, hasSrt:true, hasOutput:true, addedAt:1}));
      window.scanRoots = [];
      window.scanTimes = [];
      window.playedAudio = '';
      HTMLMediaElement.prototype.play = function() { window.playedAudio = this.src; return Promise.resolve(); };
      window.deleteRoots = [];
      window.testConfig = { projectRoot:'/project', azureKey:'key', azureRegion:'southeastasia', azureVoice:'voice', azureVoiceStyle:'', ttsProvider:'azure', vieneuVoice:'Hữu Quân', vieneuSteps:16, vieneuFavorites:[], vieneuTurboVoice:'Hải Đăng', vieneuTurboBatchSize:8, vieneuTurboFavorites:[], livePlayback:false, geminiKeys:'', aiProvider:'gemini', geminiModel:'model', aiBaseUrl:'', aiModel:'', aiApiKey:'', playlists:[{id:'p',projectRoot:'/project',name:'Test',videoPaths:['one.mp4','two.mp4','three.mp4']}] };
      window.__TAURI_INTERNALS__ = { transformCallback: () => 1, unregisterCallback: () => {}, convertFileSrc: () => 'data:video/mp4;base64,', invoke: async (cmd,args) => {
        if(cmd==='get_config') return window.testConfig;
        if(cmd==='get_ffmpeg_status') return {ready:true,path:'ffmpeg',message:'OK'};
        if(cmd==='scan_videos') { window.scanRoots.push(args.root); window.scanTimes.push(performance.now()); const result = args.root === '/other' ? [{relativePath:'other.mp4',hasSrt:true,hasOutput:false,addedAt:1}] : [...window.testVideos]; if(window.holdScan && args.root === '/project') { await new Promise(resolve => { window.releaseScan = resolve; }); window.oldScanReturned = true; } return result; }
        if(cmd==='save_config') { if(window.holdSave) await new Promise(resolve => { window.releaseSave = resolve; }); if(JSON.stringify(args.expectedConfig)!==JSON.stringify(window.testConfig)) throw 'Thiết lập đã thay đổi ở cửa sổ khác'; window.testConfig=args.config; return {createdDirs:[]}; }
        if(cmd==='import_youtube') { window.importRoot=args.request.root; await new Promise(resolve => { window.releaseImport = resolve; }); return {relativePath:'other.mp4', subtitleLanguage:'vi', videos:[{relativePath:'other.mp4',hasSrt:true,hasOutput:false,addedAt:1}]}; }
        if(cmd==='remove_deleted_from_playlists') { window.testConfig = {...window.testConfig, playlists:window.testConfig.playlists.map(p => p.projectRoot===args.root ? {...p,videoPaths:p.videoPaths.filter(v=>!args.paths.includes(v))} : p)}; return window.testConfig; }
        if(cmd==='delete_video') { window.deleteRoots.push(args.root); if(window.holdDelete) await new Promise(resolve => { window.releaseDelete = resolve; }); if(args.relativePath==='two.mp4' && !window.failAfterDelete) throw 'simulated failure'; window.testVideos=window.testVideos.filter(v=>v.relativePath!==args.relativePath); if(args.relativePath==='two.mp4') throw 'SRT removal failed'; return {videos:window.testVideos}; }
        if(cmd==='plugin:event|listen') return 1;
        return null;
      }};
    ''')
    page.goto('http://127.0.0.1:4178', wait_until='networkidle')
    page.get_by_role('button', name='Thiết lập', exact=True).click()
    page.get_by_role('button', name='Giọng nói', exact=True).click()
    page.get_by_role('button', name='VieNeu Nano', exact=False).click()
    page.get_by_role('button', name='Nghe thử giọng').click()
    page.wait_for_function("window.playedAudio.includes('/vieneu-nano-previews/0.mp3')")
    page.locator('#vieneu-voice').select_option('Mỹ Duyên')
    page.get_by_role('button', name='Nghe thử giọng').click()
    page.wait_for_function("window.playedAudio.includes('/vieneu-nano-previews/2.mp3')")
    page.get_by_role('button', name='VieNeu Turbo', exact=False).click()
    assert page.locator('#vieneu-turbo-voice option').count() == 25
    assert page.locator('#vieneu-turbo-batch').get_attribute('min') == '8'
    assert page.locator('#vieneu-turbo-batch').get_attribute('max') == '64'
    assert page.locator('#vieneu-turbo-batch').input_value() == '8'
    page.locator('#vieneu-turbo-batch').fill('64')
    assert page.locator('#vieneu-turbo-batch').input_value() == '64'
    page.locator('#vieneu-turbo-batch').fill('8')
    page.get_by_role('button', name='Nghe thử giọng').click()
    page.wait_for_function("window.playedAudio.includes('/vieneu-turbo-previews/4.mp3')")
    page.locator('#vieneu-turbo-voice').select_option('Mỹ Duyên')
    page.get_by_role('button', name='Nghe thử giọng').click()
    page.wait_for_function("window.playedAudio.includes('/vieneu-turbo-previews/19.mp3')")
    page.get_by_role('button', name='Thư viện', exact=False).click()
    page.get_by_role('button', name='Dạng lưới').click()
    page.get_by_role('checkbox', name='Chọn one.mp4').check()
    page.get_by_role('checkbox', name='Chọn two.mp4').check()
    assert page.get_by_role('button', name='Xóa đã chọn (2)').is_enabled()
    page.once('dialog', lambda dialog: dialog.dismiss())
    page.get_by_role('button', name='Xóa đã chọn (2)').click()
    assert page.evaluate('window.testVideos.length') == 3
    page.once('dialog', lambda dialog: dialog.accept())
    page.get_by_role('button', name='Xóa đã chọn (2)').click()
    page.get_by_text('Đã xóa 1/2 video.', exact=False).wait_for()
    assert page.evaluate('window.testVideos.map(v=>v.relativePath)') == ['two.mp4', 'three.mp4']
    assert page.evaluate('window.testConfig.playlists[0].videoPaths') == ['two.mp4', 'three.mp4']
    assert page.get_by_role('checkbox', name='Chọn two.mp4').is_checked()
    page.get_by_role('button', name='Thu gọn tiến độ').focus()
    page.keyboard.press('Enter')
    assert page.get_by_role('button', name='Mở tiến độ và nhật ký', exact=False).is_visible()
    assert page.get_by_role('button', name='Mở tiến độ và nhật ký', exact=False).evaluate('(e) => e === document.activeElement')
    page.keyboard.press('Enter')
    assert page.get_by_role('button', name='Thu gọn tiến độ').evaluate('(e) => e === document.activeElement')
    assert page.locator('.progress-value strong').inner_text() == '0'
    page.get_by_role('button', name='Chọn tất cả hiển thị').click()
    assert page.get_by_role('checkbox', name='Chọn three.mp4').is_checked()
    page.get_by_role('button', name='Dạng danh sách').click()
    assert page.get_by_role('checkbox', name='Chọn three.mp4').is_checked()
    page.get_by_role('checkbox', name='Chọn three.mp4').uncheck()
    page.evaluate('window.failAfterDelete = true')
    page.once('dialog', lambda dialog: dialog.accept())
    page.get_by_role('button', name='Xóa đã chọn (1)').click()
    page.get_by_text('Đã xóa 1/1 video.', exact=False).wait_for()
    assert page.evaluate('window.testConfig.playlists[0].videoPaths') == ['three.mp4']
    assert page.get_by_text('SRT removal failed', exact=False).is_visible()
    quality = page.locator('#youtube-quality')
    assert quality.evaluate('(e) => e.scrollWidth <= e.clientWidth')
    page.set_viewport_size({'width': 1100, 'height': 675})
    assert page.locator('.progress-value strong').evaluate('''e => {
      e.textContent = '100'; const text = e.getBoundingClientRect();
      const col = e.closest('.job-col').getBoundingClientRect();
      return text.top >= col.top && text.bottom <= col.bottom;
    }''')
    page.reload(wait_until='networkidle')
    page.get_by_role('checkbox', name='Chọn one.mp4').check()
    page.evaluate('window.holdDelete = true')
    page.once('dialog', lambda dialog: dialog.accept())
    page.get_by_role('button', name='Xóa đã chọn (1)').click()
    page.wait_for_function('window.releaseDelete !== undefined')
    assert page.get_by_role('button', name='Thiết lập', exact=True).is_disabled()
    assert page.get_by_role('button', name='Playlist', exact=True).is_disabled()
    assert page.get_by_role('button', name='Thêm', exact=True).is_disabled()
    page.evaluate('window.holdDelete = false; window.releaseDelete()')
    page.get_by_text('Đã xóa 1/1 video.', exact=False).wait_for()
    assert page.evaluate('window.testConfig.projectRoot') == '/project'
    page.get_by_role('button', name='Thiết lập', exact=True).click()
    page.evaluate('window.holdSave = true')
    page.get_by_role('button', name='Lưu thiết lập').click()
    page.wait_for_function('window.releaseSave !== undefined')
    page.get_by_role('button', name='Thư viện', exact=False).click()
    page.get_by_role('checkbox', name='Chọn three.mp4').check()
    assert page.get_by_role('button', name='Xóa đã chọn (1)').is_disabled()
    page.evaluate('window.holdSave = false; window.releaseSave()')
    page.get_by_role('button', name='Thiết lập', exact=True).click()
    page.get_by_role('button', name='Thư mục dự án').click()
    page.locator('#project-root').fill('/other')
    page.get_by_role('button', name='Hướng dẫn', exact=True).click()
    page.get_by_role('button', name='Mở Thư viện').click()
    page.get_by_role('button', name='Quét lại').click()
    page.wait_for_function("window.scanRoots.length > 0 && window.scanRoots.at(-1) === '/project'")
    assert not page.get_by_role('checkbox', name='Chọn other.mp4').count()
    page.evaluate('window.holdScan = true')
    page.get_by_role('button', name='Quét lại').click()
    page.wait_for_function('window.releaseScan !== undefined')
    page.get_by_role('button', name='Thiết lập', exact=True).click()
    page.locator('#project-root').fill('/other')
    page.get_by_role('button', name='Lưu thiết lập').click()
    page.get_by_role('checkbox', name='Chọn other.mp4').wait_for()
    page.evaluate('window.holdScan = false; window.releaseScan()')
    page.wait_for_function('window.oldScanReturned === true')
    assert page.get_by_role('checkbox', name='Chọn other.mp4').is_visible()
    assert not page.get_by_role('checkbox', name='Chọn three.mp4').count()
    page.locator('#youtube-url').fill('https://www.youtube.com/watch?v=example')
    page.get_by_role('button', name='Tải từ YouTube').click()
    page.wait_for_function('window.releaseImport !== undefined')
    assert page.evaluate('window.importRoot') == '/other'
    assert page.get_by_role('button', name='Thiết lập', exact=True).is_disabled()
    assert page.get_by_role('button', name='Xóa đã chọn', exact=False).is_disabled()
    page.evaluate('window.releaseImport()')
    page.get_by_text('Đã tải other.mp4', exact=False).wait_for()
    page.get_by_role('button', name='Thiết lập', exact=True).click()
    page.evaluate('window.scanTimes = []')
    page.wait_for_function('window.scanTimes.length >= 3', timeout=11000)
    intervals = page.evaluate('window.scanTimes.slice(0, 3).map((t, i, a) => i ? t - a[i - 1] : 3000)')
    assert all(2900 <= interval < 4000 for interval in intervals), intervals
    page.reload(wait_until='networkidle')
    page.get_by_role('checkbox', name='Chọn one.mp4').check()
    page.evaluate('window.holdDelete = true')
    page.once('dialog', lambda dialog: dialog.accept())
    page.get_by_role('button', name='Xóa đã chọn (1)').click()
    page.wait_for_function('window.releaseDelete !== undefined')
    page.evaluate("window.testConfig = {...window.testConfig, projectRoot:'/other'}; window.holdDelete = false; window.releaseDelete()")
    page.get_by_text('Dự án đã đổi ở cửa sổ khác', exact=False).wait_for()
    assert page.evaluate('window.deleteRoots') == ['/project']
    assert page.evaluate('window.testConfig.projectRoot') == '/other'
    page.get_by_role('checkbox', name='Chọn other.mp4').wait_for()
    page.once('dialog', lambda dialog: dialog.accept('Playlist mới'))
    page.get_by_role('button', name='Playlist', exact=True).click()
    page.get_by_text('Đã tạo playlist', exact=False).wait_for()
    assert page.evaluate('window.testConfig.projectRoot') == '/other'
    assert page.evaluate("window.testConfig.playlists[0].videoPaths") == ['two.mp4', 'three.mp4']
    page.reload(wait_until='networkidle')
    page.get_by_role('button', name='Thiết lập', exact=True).click()
    page.get_by_role('button', name='Thư mục dự án').click()
    page.locator('#project-root').fill('/other')
    page.get_by_role('button', name='Hướng dẫn', exact=True).click()
    page.get_by_role('button', name='Mở Thư viện').click()
    assert page.locator('.root-chip').inner_text() == '/project'
    page.get_by_role('checkbox', name='Chọn one.mp4').check()
    def confirm_project(dialog):
        assert 'Thư mục dự án: /project' in dialog.message
        dialog.accept()
    page.once('dialog', confirm_project)
    page.get_by_role('button', name='Xóa đã chọn (1)').click()
    page.get_by_text('Đã xóa 1/1 video.', exact=False).wait_for()
    page.get_by_role('button', name='Thiết lập', exact=True).click()
    assert page.locator('#project-root').input_value() == '/other'
    page.reload(wait_until='networkidle')
    page.get_by_role('button', name='Thiết lập', exact=True).click()
    page.locator('#azure-key').fill('draft-key')
    page.get_by_role('button', name='Hướng dẫn', exact=True).click()
    page.get_by_role('button', name='Mở Thư viện').click()
    page.get_by_role('checkbox', name='Chọn one.mp4').check()
    page.evaluate("window.testConfig = {...window.testConfig, azureRegion:'westus'}")
    page.once('dialog', lambda dialog: dialog.accept())
    page.get_by_role('button', name='Xóa đã chọn (1)').click()
    page.get_by_text('Đã xóa 1/1 video.', exact=False).wait_for()
    page.get_by_role('button', name='Thiết lập', exact=True).click()
    assert page.locator('#azure-key').input_value() == 'draft-key'
    assert page.locator('#azure-region').input_value() == 'westus'
    page.get_by_role('button', name='Lưu thiết lập').click()
    page.wait_for_function("window.testConfig.azureRegion === 'westus' && window.testConfig.azureKey === 'draft-key'")
    page.reload(wait_until='networkidle')
    page.get_by_role('button', name='Thiết lập', exact=True).click()
    page.locator('#azure-key').fill('draft-key')
    page.get_by_role('button', name='Hướng dẫn', exact=True).click()
    page.get_by_role('button', name='Mở Thư viện').click()
    page.get_by_role('checkbox', name='Chọn one.mp4').check()
    page.evaluate("window.testConfig = {...window.testConfig, projectRoot:'/other'}")
    page.once('dialog', lambda dialog: dialog.accept())
    page.get_by_role('button', name='Xóa đã chọn (1)').click()
    page.get_by_text('Dự án đã đổi ở cửa sổ khác', exact=False).wait_for()
    page.get_by_role('checkbox', name='Chọn other.mp4').wait_for()
    page.get_by_role('button', name='Thiết lập', exact=True).click()
    assert page.locator('#azure-key').input_value() == 'draft-key'
    print('PASS: grid/list selection, confirmation, partial deletes, playlist, progress toggle, quality width')
    browser.close()
