const fs=require('fs');
fs.appendFileSync('src/components/RenamePanel.vue', process.env.TPL, 'utf8');
console.log('ok');
