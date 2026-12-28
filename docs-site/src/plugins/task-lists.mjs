/** Gives the boxes of a `- [ ]` list a name, which screen readers would otherwise miss. */
export const taskLists = {
  name: 'task-lists',
  element: {
    filter: ['input'],
    visit(node, ctx) {
      if (node.properties.type !== 'checkbox') return;
      ctx.setProperty(node, 'ariaLabel', node.properties.checked ? 'Done' : 'To do');
    },
  },
};
