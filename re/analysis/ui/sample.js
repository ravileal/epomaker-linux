(() => {
  const vis = el => {
    const r = el.getBoundingClientRect();
    return el.offsetParent !== null && r.width > 0 && r.height > 0;
  };
  const fonts = {}, bgs = {}, colors = {}, radii = {}, shadows = {};
  const bump = (o, k) => { if (k && k !== 'none' && k !== 'normal') o[k] = (o[k] || 0) + 1; };
  for (const el of document.querySelectorAll('*')) {
    if (!vis(el)) continue;
    const cs = getComputedStyle(el);
    const text = (el.childNodes.length === 1 && el.firstChild.nodeType === 3)
      ? el.textContent.trim() : '';
    if (text) {
      bump(fonts, [cs.fontFamily.split(',')[0].replace(/"/g, ''),
                   cs.fontSize, cs.fontWeight, cs.lineHeight].join(' | '));
      bump(colors, cs.color);
    }
    if (cs.backgroundColor !== 'rgba(0, 0, 0, 0)') bump(bgs, cs.backgroundColor);
    if (cs.borderRadius !== '0px') bump(radii, cs.borderRadius);
    if (cs.boxShadow !== 'none') bump(shadows, cs.boxShadow.slice(0, 90));
  }
  const top = (o, n) => Object.entries(o).sort((a, b) => b[1] - a[1]).slice(0, n);
  return {
    fonts: top(fonts, 16), bgs: top(bgs, 16), colors: top(colors, 12),
    radii: top(radii, 10), shadows: top(shadows, 8),
    rootFont: getComputedStyle(document.body).fontFamily,
  };
})()