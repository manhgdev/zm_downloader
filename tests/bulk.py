"""Run against a local zm-server. Media and collection requests are mocked."""
import os
from playwright.sync_api import sync_playwright

base = os.getenv('ZM_URL', 'http://127.0.0.1:8080')
with sync_playwright() as pw:
    browser = pw.chromium.launch(channel='chrome')
    page = browser.new_page()
    errors, batches = [], []
    page.on('pageerror', lambda exc: errors.append(str(exc)))
    page.set_default_timeout(4500)
    page.add_init_script("localStorage.setItem('zm.mode','real')")
    def jobs(route):
        if route.request.method != 'POST':
            return route.fulfill(json={'jobs': []})
        urls = route.request.post_data_json['urls']
        batches.append(urls)
        route.fulfill(json={'jobs': [{'url': u} for u in urls], 'errors': []})
    page.route('**/api/jobs', jobs)
    page.route('**/api/collections', lambda route: route.fulfill(json={
        'title': 'Test channel', 'partial': True,
        'items': [{'url': f'https://www.youtube.com/watch?v={i:011}', 'title': f'Clip {i}', 'duration': i, 'views': i, 'date': '2026-01-01'} for i in range(50)]}))
    page.goto(base)
    def click(action):
        page.locator(f'[data-act="{action}"]').first.click()
    click('batch')
    page.wait_for_selector('[data-act=bulkscan]:enabled')
    links = [f'https://example.org/{i}.mp4' for i in range(1000)]
    page.locator('#bulk-file').set_input_files({'name':'list.csv','mimeType':'text/csv','buffer':('url,title\n'+'\n'.join(f'"{x}","Example, title"' for x in links+links[:5])).encode()})
    page.wait_for_selector('[data-act=bulksend]')
    assert '1000' in page.locator('[data-act=bulksend]').inner_text()
    click('bulksend')
    page.wait_for_function("document.querySelector('.bulk [role=status]').textContent.includes('1000 / 1000')")
    assert len(batches) == 50 and sum(batches, []) == links
    click('collection')
    page.fill('#bulk-text', 'https://www.youtube.com/@example')
    click('bulkscan')
    page.wait_for_selector('[data-row]')
    assert page.locator('[data-row]').count() == 40
    page.fill('#bulk-min', '45')
    page.locator('#bulk-min').press('Tab')
    assert page.locator('[data-row]').count() == 5
    click('bulknone')
    page.locator('[data-row]').first.check()
    click('bulksend')
    page.wait_for_function("document.querySelector('.bulk [role=status]').textContent.includes('1 / 1')")
    assert batches[-1] == ['https://www.youtube.com/watch?v=00000000045']
    page.set_viewport_size({'width': 360, 'height': 760})
    page.wait_for_timeout(300)
    assert page.evaluate('document.querySelector(".bulk").getBoundingClientRect().right <= innerWidth')
    page.reload()
    page.wait_for_selector('[data-act=analyze]')
    click('collection')
    page.wait_for_selector('[data-row]')
    assert page.locator('[data-row]').count() == 5
    assert page.locator('[data-row]:checked').count() == 0
    page.set_viewport_size({'width': 1280, 'height': 800})
    page.evaluate("""localStorage.setItem('zm.following', JSON.stringify([{id:'ctest',name:'Sample',url:'https://www.youtube.com/@sample/videos',src:'YouTube',av:0,autoDownload:true}]))""")
    scans = []
    def discover(route):
        scans.append(1)
        ids = ['aaaaaaaaaaa'] if len(scans) == 1 else ['bbbbbbbbbbb', 'aaaaaaaaaaa']
        route.fulfill(json={'items': [{'url': 'https://www.youtube.com/watch?v='+i, 'title':i} for i in ids]})
    page.route('**/api/discover', discover)
    page.goto(base + '/#following')
    page.reload()
    page.wait_for_function("JSON.parse(localStorage.getItem('zm.following'))[0]?.seen?.length === 1")
    assert len(batches) == 51
    click('followscan')
    page.wait_for_function("JSON.parse(localStorage.getItem('zm.following'))[0]?.seen?.length === 2",timeout=13000)
    assert batches[-1] == ['https://www.youtube.com/watch?v=bbbbbbbbbbb']
    click('followauto')
    assert page.locator('[data-act=followauto]').get_attribute('aria-pressed') == 'false'
    assert not errors, errors
    browser.close()
    print('Bulk queue, dedup, selection, filters and mobile layout passed')
