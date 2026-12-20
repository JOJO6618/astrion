const count = document.querySelector('output');
document.querySelector('button').addEventListener('click', () => { count.value = String(Number(count.value) + 1); });
const ctx = document.querySelector('canvas').getContext('2d');
ctx.font = '22px sans-serif';
ctx.fillStyle = 'white';
ctx.fillText('Canvas 4826', 5, 28);
