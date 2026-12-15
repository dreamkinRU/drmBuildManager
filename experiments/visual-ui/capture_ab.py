#!/usr/bin/env python3
"""Actual Chromium screenshots of STATIC HTML mockups, not running products."""
import asyncio
import hashlib
import json
import os
import platform
from pathlib import Path
from playwright.async_api import async_playwright

HERE=Path(__file__).resolve().parent
OUT=HERE/"evidence"
OUT.mkdir(exist_ok=True)

async def main():
    report={"protocol":"drmVisualApproval/v1","comparison_kind":"rendered-static-html-prototype",
       "product_runtime":"NOT RUN","windows10_acceptance":"NOT RUN",
       "host_os":platform.platform(),"screenshots":[]}
    async with async_playwright() as pw:
        browser=await pw.chromium.launch(headless=True,args=["--no-sandbox"],
            executable_path=os.environ.get("CHROMIUM_PATH") or None)
        report["browser_version"]=browser.version
        for width,height in [(1440,900),(390,844)]:
            for variant in ["a","b"]:
                page=await browser.new_page(viewport={"width":width,"height":height},
                    device_scale_factor=1,locale="ru-RU",color_scheme="dark")
                errors=[]
                page.on("pageerror",lambda e: errors.append(str(e)))
                await page.set_content((HERE/f"prototype_{variant}.html").read_text(encoding="utf-8"),
                    wait_until="load")
                dimensions=await page.evaluate("""({width:innerWidth,height:innerHeight,
                  scrollWidth:document.documentElement.scrollWidth,
                  scrollHeight:document.documentElement.scrollHeight})""")
                if dimensions["scrollWidth"]>width:
                    raise RuntimeError(f"Horizontal overflow {variant} {width}: {dimensions}")
                name=f"prototype_{variant}_{width}x{height}.png"
                path=OUT/name
                await page.screenshot(path=str(path),full_page=False,animations="disabled")
                if errors: raise RuntimeError(f"JS errors {variant} {width}: {errors}")
                await page.locator("#installer").click()
                result=await page.locator("#laststep" if variant=="a" else "#step3").text_content()
                if result!=("Создать NSIS" if variant=="a" else "Установить"):
                    raise RuntimeError(f"Demo mode toggle failed: {variant}")
                report["screenshots"].append({"variant":variant.upper(),
                    "viewport":f"{width}x{height}","file":name,"size_bytes":path.stat().st_size,
                    "sha256":hashlib.sha256(path.read_bytes()).hexdigest(),
                    "layout":dimensions,"page_errors":0,"demo_mode_switch":"PASS",
                    "real_builder_execution":"NOT RUN"})
                await page.close()
        await browser.close()
    (OUT/"evidence.json").write_text(json.dumps(report,indent=2,ensure_ascii=False),encoding="utf-8")
    print(json.dumps(report,indent=2,ensure_ascii=False))

if __name__=="__main__":
    asyncio.run(main())
